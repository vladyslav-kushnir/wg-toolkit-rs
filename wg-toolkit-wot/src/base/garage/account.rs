//! The account data: everything the client knows about the account (inventory, stats,
//! quests...), sent as a resource in answer to `CMD_SYNC_DATA`, as a zlib-compressed
//! pickled dict. The client merges it in `Account._update`: a key `(name, '_r')`
//! replaces the cache entry `name` whole, a plain `name` is merged into it. A full sync
//! (the first, with revision 0) carries the `rev` it brings the client to; later syncs
//! give `prevRev` and `rev` in the `onCmdResponseExt` answer instead.
//!
//! Only the sections the client needs are given: inventory, stats, economics (what every
//! account starts with unlocked), personal missions, the spending cache and the Holiday
//! Ops hangar decoration slots.
//!
//! The vehicles of the server's configuration are always the account's, unlocked
//! whether they are in the tech tree or not. The others it researches (see
//! [`Garage::research`]) and buys (see [`Garage::buy_vehicle`]), which its state keeps.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::io;

use flate2::write::ZlibEncoder;
use flate2::Compression;

use tracing::warn;

use wgtk::res::fs::ResFilesystem;
use wgtk::pickle::{self, Value};
use wgtk::pxml::Element;

use crate::game::items::{IntCompactDescr, ItemType, TankmanDescr, VehicleDescr};
use crate::game::item_defs::{self, VehicleClass, VehicleDef, NATIONS};
use crate::game::customization_item_def::CustomizationItemDef;
use crate::game::customization_catalog::CustomizationCatalog;
use crate::game::post_progression_def::PostProgressionDefs;
use crate::game::outfit_error::OutfitError;
use crate::game::season_type::SeasonType;
use crate::game::outfit::Outfit;
use crate::game::item_prices::{ItemPrices, Price};
use crate::game::equipment_type::EquipmentType;
use crate::game::vehicle_slots::VehicleSlots;
use crate::game::tech_tree::TechTree;

use super::grant_customization_request::GrantCustomizationRequest;
use super::sell_customization_request::SellCustomizationRequest;
use super::buy_customization_request::BuyCustomizationRequest;
use super::device_sequence_request::DeviceSequenceRequest;
use super::vehicle_setting_request::VehicleSettingRequest;
use super::apply_outfit_request::ApplyOutfitRequest;
use super::buy_and_equip_request::BuyAndEquipRequest;
use super::toggle_switch_request::ToggleSwitchRequest;
use super::switch_layout_request::SwitchLayoutRequest;
use super::equipment_request::EquipmentRequest;
use super::sell_item_request::SellItemRequest;
use super::buy_item_request::BuyItemRequest;
use super::layout_request::{EquipmentSlot, LayoutRequest};
use super::device_request::DeviceRequest;
use super::fitting_rules::FittingRules;
use super::vehicle_setups::VehicleSetups;
use super::removal_cost::RemovalCost;
use super::toy_catalog::ToyCatalog;
use super::setup_group::SetupGroup;
use super::state::AccountState;
use super::refusal::Refusal;
use super::holiday_ops;
use super::event::Events;
use super::shop;


/// The garage slots and barracks berths of every account, plenty.
const SLOTS: i64 = 100;
const BERTHS: i64 = 100;

/// The types of the items the account keeps in a stock, outside its vehicles: optional
/// devices, shells and equipment, whose inventory tables are counts by integer descriptor.
/// Our choice.
const STOCK_ITEM_TYPES: [ItemType; 3] = [ItemType::OptionalDevice, ItemType::Shell, ItemType::Equipment];

/// The most of an item a request may buy or sell at once, which keeps totals in range.
/// Our choice.
const MAX_ITEM_COUNT: i64 = 1_000_000;

/// The inventory tables of a vehicle's consumables and battle boosters.
const EQUIPMENT_TABLES: [&str; 4] = ["eqs", "eqsLayout", "boosters", "boostersLayout"];

/// The inventory tables of a vehicle's optional devices: their layouts, and its compact
/// descriptor that carries those it wears.
const DEVICE_TABLES: [&str; 2] = ["devicesLayout", "compDescr"];

/// The inventory tables that change as a vehicle's setups are switched: the setups it is
/// on, and everything it carries, which each setup's layouts hold.
const SWITCH_TABLES: [&str; 9] = [
    "layoutIndexes",
    "shells",
    "shellsLayout",
    "eqs",
    "eqsLayout",
    "boosters",
    "boostersLayout",
    "devicesLayout",
    "compDescr",
];

/// The vehicle key of the customization items bound to no vehicle, `UNBOUND_VEH_KEY`
/// (`common/items/components/c11n_constants.py:316`).
const UNBOUND_VEHICLE_KEY: i64 = 0;

/// The key of the customization items the account owns in the customization table of the
/// inventory, `CustomizationInvData.ITEMS` (`common/constants.py:2409-2416`).
const CUSTOMIZATION_ITEMS: i64 = 1;

/// The key of the outfits of the vehicles in the customization table, `OUTFITS`.
const CUSTOMIZATION_OUTFITS: i64 = 2;

/// The key of the items the vehicles wear in the customization table, `DRESSED`.
const CUSTOMIZATION_DRESSED: i64 = 4;

/// The inventory tables of one item type, by the tables' names, then by inventory id.
type InventoryTables = BTreeMap<&'static str, BTreeMap<Value, Value>>;

/// A player's account, standing in for its stored one.
#[derive(Debug, Clone)]
pub struct Garage {
    /// Its vehicles, whose inventory ids are their indices from 1: those the server's
    /// configuration gives, then those the account bought, in the order it bought them.
    pub vehicles: Vec<GarageVehicle>,
    /// The events running, see [`Events`].
    events: Events,
    /// What it keeps from one session to the next, see [`AccountState`].
    state: AccountState,
    /// The decorations of Holiday Ops and the slots they hang in.
    toy_catalog: ToyCatalog,
    /// What its vehicles let it research, and the vehicles that start the trees.
    tech_tree: Arc<TechTree>,
    /// The price of each vehicle.
    vehicle_prices: HashMap<IntCompactDescr, Price>,
    /// The vehicles the shop doesn't sell.
    vehicles_not_in_shop: HashSet<IntCompactDescr>,
    /// The price of each item that is not a vehicle.
    item_prices: HashMap<IntCompactDescr, Price>,
    /// The items, not vehicles, the shop doesn't sell.
    items_not_in_shop: HashSet<IntCompactDescr>,
    /// What fits which vehicle: the rules for its optional devices and equipment.
    fitting: FittingRules,
    /// The customization items of the game, which its outfits wear and its shop sells.
    customization: CustomizationCatalog,
    /// The post-progression features of the game, whose ids the vehicles' setup switching
    /// is told by.
    post_progression_defs: PostProgressionDefs,
    /// Whether the vehicles that have a post-progression tree can switch their setups, and
    /// the vehicles that earned it are elite, see [`Self::with_setup_switching`].
    setup_switching: bool,
}

/// A vehicle of the account, as bought: the default modules and ammunition, no
/// equipment, and a new crew trained for it (full role experience, no skills).
#[derive(Debug, Clone)]
pub struct GarageVehicle {
    /// Its name, as its nation's list gives it, `G42_Maus` say.
    pub name: String,
    /// Its descriptor: nation, type and modules.
    pub descr: VehicleDescr,
    /// Its class, as its definition's tags give it.
    pub class: VehicleClass,
    /// Its crew, in crew order, whose inventory ids follow those of the crews of the
    /// vehicles before.
    pub crew_descrs: Vec<TankmanDescr>,
    /// What it keeps of its loadouts and settings: its shells, as they are bought, until
    /// they change.
    pub setups: VehicleSetups,
    /// The shells its gun fires, by integer descriptor, in the order of its definition.
    pub shell_descrs: Vec<IntCompactDescr>,
    /// How many shells its gun holds, the most its shells can add up to.
    pub max_ammo: u32,
    /// Its level and tags, and how many optional devices, consumables and battle boosters
    /// it holds.
    pub slots: VehicleSlots,
    /// Whether its definition gives it a post-progression tree: only such vehicles can
    /// have setups to switch.
    pub has_post_progression_tree: bool,
}

/// What a research costs and unlocks, once granted.
struct ResearchPlan {
    /// What it costs, in experience.
    xp_cost: i64,
    /// The items it unlocks, by integer descriptor: the item, and the default modules of
    /// a vehicle.
    items: Vec<i64>,
}

/// What a vehicle or items cost, once granted.
struct PurchasePlan {
    /// What it costs, in credits.
    credits: i64,
    /// What it costs, in gold.
    gold: i64,
}

/// What filling a vehicle with a layout of shells changes, once granted.
struct FillPlan {
    /// The vehicle's index in the account's vehicles.
    vehicle_index: usize,
    /// The shells it ends up with, `[shell, count, ...]`.
    shells: Vec<i64>,
    /// What the shells it lacks cost, once those of the stock are used.
    cost: PurchasePlan,
    /// How the stock changes, by integer descriptor: shells taken off it to fill the
    /// vehicle, or given back to it by emptying the vehicle.
    stock_changes: Vec<(i64, i64)>,
    /// The equipment layout that goes with the shells, if the request has one.
    equipment: Option<EquipmentPlan>,
}

/// What putting outfits on a vehicle, or buying customization items, changes and costs, once
/// granted.
struct OutfitPlan {
    /// The vehicle's type descriptor, which its outfits are kept by; for a purchase, the key
    /// of the vehicle the items are bound to, if they are.
    vehicle: i64,
    /// What the items the vehicle lacks cost, once those the account owns are used.
    cost: PurchasePlan,
    /// How the account's customization items change, as `(integer descriptor, vehicle key,
    /// change)`.
    item_changes: Vec<(i64, i64, i64)>,
    /// The outfit of each season it sets, `None` to clear it.
    outfit_changes: Vec<(SeasonType, Option<Vec<u8>>)>,
    /// The items the vehicle wore before, how many of each.
    worn_before: BTreeMap<i64, i64>,
}

/// What a change of the customization touched, which its diff of the inventory is made of.
struct StylingTouch {
    /// The counts of items it changed, as `(integer descriptor, vehicle key)`.
    items: Vec<(i64, i64)>,
    /// The type descriptor of the vehicle whose outfits it changed, 0 if it changed none.
    vehicle: i64,
    /// The seasons of that vehicle it changed the outfit of.
    seasons: Vec<SeasonType>,
    /// The items that vehicle wore before.
    worn_before: BTreeMap<i64, i64>,
}

impl StylingTouch {

    /// A change of these counts, as `(integer descriptor, vehicle key, change)`, of no vehicle's
    /// outfits.
    fn of_items(changes: &[(i64, i64, i64)]) -> Self {
        Self {
            items: changes.iter().map(|change| (change.0, change.1)).collect(),
            vehicle: UNBOUND_VEHICLE_KEY,
            seasons: Vec::new(),
            worn_before: BTreeMap::new(),
        }
    }

}

/// What setting a vehicle's equipment changes and costs, once granted.
struct EquipmentPlan {
    /// The vehicle's index in the account's vehicles.
    vehicle_index: usize,
    /// The consumables it ends up with, one per slot, `0` for an empty one.
    consumables: Vec<i64>,
    /// The battle boosters it ends up with, one per slot, `0` for an empty one.
    boosters: Vec<i64>,
    /// What the equipment it lacks costs, once those of the stock are used.
    cost: PurchasePlan,
    /// How the stock changes, by integer descriptor: equipment taken off it to be fitted,
    /// or given back to it by being taken off the vehicle.
    stock_changes: Vec<(i64, i64)>,
}

/// What setting a vehicle's optional devices changes and costs, once granted.
struct DevicePlan {
    /// The vehicle's index in the account's vehicles.
    vehicle_index: usize,
    /// The devices it ends up with, one per slot, `0` for an empty one.
    devices: Vec<i64>,
    /// What the devices it lacks, and the removals it pays for, cost.
    cost: PurchasePlan,
    /// How the stock changes, by integer descriptor: devices taken off it to be fitted,
    /// or given back to it by being taken off the vehicle.
    stock_changes: Vec<(i64, i64)>,
}

impl Garage {

    /// An account with the given vehicles, in a world where these events run, with this
    /// kept state, and those it bought. `prices` tell what the vehicles cost.
    pub fn new(
        fs: &ResFilesystem,
        vehicle_defs: &[VehicleDef],
        events: Events,
        state: AccountState,
        tech_tree: Arc<TechTree>,
        prices: &ItemPrices,
    ) -> io::Result<Self> {

        let mut passports = HashMap::new();
        let mut vehicles = Vec::new();
        for def in vehicle_defs {
            vehicles.push(GarageVehicle::new(fs, &mut passports, def)?);
        }

        for bought in state.bought_vehicles() {

            let owned = vehicles.iter().any(|vehicle| vehicle.qualified_name() == *bought);
            if owned {
                continue;
            }

            let (nation, name) = bought.split_once(':')
                .ok_or_else(|| item_defs::invalid(format!("expected <nation>:<name> for a bought vehicle, got {bought}")))?;
            let def = VehicleDef::load(fs, nation, name)?;
            vehicles.push(GarageVehicle::new(fs, &mut passports, &def)?);

        }

        for vehicle in &mut vehicles {
            if let Some(setups) = state.vehicle_setups(&vehicle.qualified_name()) {
                vehicle.setups = setups.clone();
            }
        }

        let vehicle_prices = prices.prices.iter()
            .filter(|(descr, _)| descr.item_type == ItemType::Vehicle)
            .copied()
            .collect();
        let vehicles_not_in_shop = prices.not_in_shop_descrs.iter()
            .filter(|descr| descr.item_type == ItemType::Vehicle)
            .copied()
            .collect();
        let item_prices = prices.prices.iter()
            .filter(|(descr, _)| descr.item_type != ItemType::Vehicle)
            .copied()
            .collect();
        let items_not_in_shop = prices.not_in_shop_descrs.iter()
            .filter(|descr| descr.item_type != ItemType::Vehicle)
            .copied()
            .collect();

        Ok(Self {
            vehicles,
            events,
            state,
            toy_catalog: ToyCatalog::load(fs)?,
            tech_tree,
            vehicle_prices,
            vehicles_not_in_shop,
            item_prices,
            items_not_in_shop,
            fitting: FittingRules::load(fs)?,
            customization: prices.customization.clone(),
            post_progression_defs: PostProgressionDefs::load(fs)?,
            setup_switching: false,
        })

    }

    /// The same account, with its vehicles' setup switching on or off. On, the vehicles
    /// that have a post-progression tree are given the two features that switch setups,
    /// which the client needs to offer the switch, and the vehicles the account has
    /// researched the next ones of are elite, which the client needs to ask for it.
    pub fn with_setup_switching(mut self, enabled: bool) -> Self {
        self.setup_switching = enabled;
        self
    }

    /// Whether setup switching is on, see [`Self::with_setup_switching`].
    pub fn setup_switching(&self) -> bool {
        self.setup_switching
    }

    /// The events running.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// What it keeps from one session to the next.
    pub fn state_mut(&mut self) -> &mut AccountState {
        &mut self.state
    }

    /// A vehicle, by inventory id.
    pub fn vehicle(&self, vehicle_id: i64) -> Option<&GarageVehicle> {
        self.vehicles.get(usize::try_from(vehicle_id).ok()?.checked_sub(1)?)
    }

    /// The `tokens` of the account's sync: those it was granted, and the ones it always holds.
    pub fn tokens_data(&self) -> Value {
        self.state.tokens_data(&holiday_ops::standing_tokens(&self.state))
    }

    /// Raise the Holiday Ops customization object of this name one level, and give what it
    /// changed, if the object was raised.
    pub fn upgrade_object(&mut self, name: &str) -> io::Result<Option<holiday_ops::ObjectUpgrade>> {
        holiday_ops::upgrade_object(&mut self.state, &self.toy_catalog, name)
    }

    /// Mark the Holiday Ops toys of a decoration slot as seen, and give the diff of the
    /// account's sync it makes, if the slot is open.
    pub fn see_toys(&mut self, slot_id: i64) -> io::Result<Option<Vec<(&'static str, Value)>>> {
        let changed = holiday_ops::see_toys(&mut self.state, &self.toy_catalog, slot_id)?;
        Ok(changed.map(|changed| vec![("holidayOps", changed)]))
    }

    /// Hang a Holiday Ops toy in a decoration slot, by their ids, and give the diff of the
    /// account's sync it makes, if the toy was hung.
    pub fn hang_toy(&mut self, slot_id: i64, toy_id: i64) -> io::Result<Option<Vec<(&'static str, Value)>>> {
        let changed = holiday_ops::hang_toy(&mut self.state, &self.toy_catalog, slot_id, toy_id)?;
        Ok(changed.map(|changed| vec![("holidayOps", changed)]))
    }

    /// Collect the day's Holiday Ops resources, at this time in seconds since the epoch, and
    /// give the diff of the account's sync it makes, if there was something to collect.
    pub fn collect_resources(&mut self, now: i64) -> io::Result<Option<Vec<(&'static str, Value)>>> {

        let event_start = self.events.holiday_ops_window().0;
        let Some(_) = holiday_ops::collect_resources(&mut self.state, event_start, now)? else { return Ok(None) };

        Ok(Some(vec![
            ("holidayOps", wgtk::pickle!({"resourceCollecting": (holiday_ops::resource_collecting_data(&self.state))})),
            ("cache", wgtk::pickle!({"dynamicCurrencies": (self.state.currencies_data())})),
        ]))

    }

    /// Convert this amount of the Holiday Ops resource at the first index into the one at the
    /// second, and give the diff of the account's sync it makes, if it was converted.
    pub fn convert_resources(&mut self, from_index: i64, to_index: i64, amount: i64) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        if let Err(refusal) = holiday_ops::convert_resources(&mut self.state, from_index, to_index, amount)? {
            return Ok(Err(refusal));
        }

        Ok(Ok(vec![self.currencies_diff()]))

    }

    /// Give the account this amount of the Holiday Ops resource at this index, the
    /// developer command, and give the diff of the account's sync it makes, if it was given.
    pub fn add_resources(&mut self, amount: i64, index: i64) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        if let Err(refusal) = holiday_ops::add_resources(&mut self.state, amount, index)? {
            return Ok(Err(refusal));
        }

        Ok(Ok(vec![self.currencies_diff()]))

    }

    /// Keep the Holiday Ops experience bonus the account chose, and give the diff of the
    /// account's sync it makes, if the choice was valid.
    pub fn choose_xp_bonus(&mut self, choice: i64) -> io::Result<Option<Vec<(&'static str, Value)>>> {
        let changed = holiday_ops::choose_xp_bonus(&mut self.state, choice)?;
        Ok(changed.map(|changed| vec![("holidayOps", changed)]))
    }

    /// The diff of the account's sync that gives the balance of each Holiday Ops resource.
    fn currencies_diff(&self) -> (&'static str, Value) {
        ("cache", wgtk::pickle!({"dynamicCurrencies": (self.state.currencies_data())}))
    }

    /// Research the item at this index of a vehicle's research, as the client numbers
    /// them, and give the diff of the account's sync it makes if it was researched. The
    /// vehicle's own experience is spent first, then the free experience; a vehicle comes
    /// with its default modules. Following the client's own checks, `UnlockItemValidator`.
    pub fn research(&mut self, vehicle: i64, unlock_index: i64) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.research_plan(vehicle, unlock_index) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        self.state.research(vehicle, plan.xp_cost, plan.items.iter().copied())?;

        let vehicle_xp = Value::Dict(BTreeMap::from([
            (Value::from(vehicle), Value::from(self.state.vehicle_xp(vehicle))),
        ]));

        let stats = wgtk::pickle!({
            "unlocks": (Value::Set(plan.items.iter().map(|&item| Value::from(item)).collect())),
            "freeXP": (self.state.free_xp()),
            "vehTypeXP": vehicle_xp,
        });

        Ok(Ok(vec![("stats", self.with_elite_vehicles(stats))]))

    }

    /// What researching the item at this index of a vehicle's research costs and
    /// unlocks, if the account may research it.
    fn research_plan(&self, vehicle: i64, unlock_index: i64) -> Result<ResearchPlan, Refusal> {

        let parent = IntCompactDescr::from_int(vehicle)
            .filter(|parent| parent.item_type == ItemType::Vehicle)
            .ok_or(Refusal::WrongArgs("not a vehicle"))?;
        let unlock_def = self.tech_tree.vehicle(parent)
            .and_then(|tree_vehicle| tree_vehicle.unlock_def(usize::try_from(unlock_index).ok()?))
            .ok_or(Refusal::WrongArgs("no such research"))?;

        let unlocks = self.unlocks();
        if !unlocks.contains(&vehicle) {
            return Err(Refusal::Failure("the vehicle is locked"));
        }
        if unlocks.contains(&unlock_def.item().to_int()) {
            return Err(Refusal::Failure("the item is already unlocked"));
        }
        if !unlock_def.required().iter().all(|required| unlocks.contains(&required.to_int())) {
            return Err(Refusal::Failure("the required items are locked"));
        }
        if self.state.vehicle_xp(vehicle) + self.state.free_xp() < unlock_def.xp_cost() {
            return Err(Refusal::Failure("not enough experience"));
        }

        let stock_modules = self.tech_tree.vehicle(unlock_def.item())
            .map(|tree_vehicle| tree_vehicle.stock_modules())
            .unwrap_or_default();

        Ok(ResearchPlan {
            xp_cost: unlock_def.xp_cost(),
            items: std::iter::once(unlock_def.item())
                .chain(stock_modules.iter().copied())
                .map(IntCompactDescr::to_int)
                .collect(),
        })

    }

    /// Buy a vehicle it researched, by integer descriptor, and give the diff of the
    /// account's sync it makes if it was bought: the vehicle comes with its default
    /// modules and shells and a full crew, for its price alone.
    pub fn buy_vehicle(&mut self, fs: &ResFilesystem, vehicle: i64) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.purchase_plan(vehicle) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let descr = IntCompactDescr::from_int(vehicle).ok_or_else(|| item_defs::invalid(format!("no vehicle {vehicle}")))?;
        let def = match VehicleDef::load_by_id(fs, descr.nation, descr.id) {
            Ok(def) => def,
            Err(e) => {
                warn!(vehicle, "Failed to load a vehicle to sell: {e}");
                return Ok(Err(Refusal::Failure("the vehicle could not be loaded")));
            }
        };

        let bought = GarageVehicle::new(fs, &mut HashMap::new(), &def)?;
        self.state.buy_vehicle(&bought.qualified_name(), plan.credits, plan.gold)?;
        self.vehicles.push(bought);

        let mut vehicle_tables = InventoryTables::new();
        let mut tankman_tables = InventoryTables::new();
        let new_vehicle = self.vehicles().last();
        Self::insert_vehicle_tables(new_vehicle.into_iter(), &mut vehicle_tables, &mut tankman_tables);

        if let Some(vehicle) = self.vehicles.last().filter(|vehicle| self.has_setup_features(vehicle)) {
            vehicle_tables.entry("postProgression")
                .or_default()
                .insert(Value::from(vehicle.descr.int_descr().to_int()), self.post_progression_row(vehicle));
        }

        let inventory = Value::Dict(BTreeMap::from([
            (Value::from(ItemType::Vehicle as i64), tables_value(vehicle_tables)),
            (Value::from(ItemType::Tankman as i64), tables_value(tankman_tables)),
        ]));

        let stats = wgtk::pickle!({
            "credits": (self.state.credits()),
            "gold": (self.state.gold()),
        });

        Ok(Ok(vec![
            ("inventory", inventory),
            ("stats", self.with_elite_vehicles(stats)),
        ]))

    }

    /// What buying a vehicle costs, if the account may buy it: it researched it, does
    /// not have it, the shop sells it for credits or gold it has, and it has a slot for it.
    fn purchase_plan(&self, vehicle: i64) -> Result<PurchasePlan, Refusal> {

        let descr = IntCompactDescr::from_int(vehicle)
            .filter(|descr| descr.item_type == ItemType::Vehicle)
            .ok_or(Refusal::WrongArgs("not a vehicle"))?;
        let price = self.vehicle_prices.get(&descr)
            .filter(|_| !self.vehicles_not_in_shop.contains(&descr))
            .ok_or(Refusal::WrongArgs("the shop does not sell the vehicle"))?;

        if !self.unlocks().contains(&vehicle) {
            return Err(Refusal::Failure("the vehicle is locked"));
        }
        if self.vehicles.iter().any(|owned| owned.descr.int_descr() == descr) {
            return Err(Refusal::Failure("the vehicle is already owned"));
        }
        if self.vehicles.len() as i64 >= SLOTS {
            return Err(Refusal::Failure("no free slot"));
        }

        let (credits, gold) = match price.currency {
            "credits" => (price.amount, 0),
            "gold" => (0, price.amount),
            _ => return Err(Refusal::WrongArgs("the vehicle is not sold for credits or gold")),
        };
        if credits > self.state.credits() || gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(PurchasePlan { credits, gold })

    }

    /// Everything the account has unlocked, by integer descriptor: what every account
    /// starts with, its vehicles and their modules, and what it researched.
    fn unlocks(&self) -> BTreeSet<i64> {

        let owned = self.vehicles.iter()
            .flat_map(|vehicle| [vehicle.descr.int_descr()].into_iter().chain(vehicle.descr.module_int_descrs()));

        self.tech_tree.initial_unlocks()
            .chain(owned)
            .map(IntCompactDescr::to_int)
            .chain(self.state.researched())
            .collect()

    }

    // -- The item stock and the vehicles' loadouts --

    /// Buy items for the stock, `CMD_BUY_ITEM`, and give the diff of the account's sync it
    /// makes if they were bought: their count in the stock, and the balances. An item priced
    /// in gold is paid with credits if the client asks, at the shop's exchange rate for
    /// shells and equipment.
    pub fn buy_item(&mut self, request: &BuyItemRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.item_purchase_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let bought = [(request.item(), request.count())];
        if let Err(refusal) = self.state.change_stock(-plan.credits, -plan.gold, &bought)? {
            return Ok(Err(refusal));
        }

        Ok(Ok(self.stock_diff(InventoryTables::new(), &[request.item()])))

    }

    /// What buying items costs, if the account may buy them: the shop sells them, it has
    /// the credits or gold, and the client's shop is the current one.
    fn item_purchase_plan(&self, request: &BuyItemRequest) -> Result<PurchasePlan, Refusal> {

        Self::check_shop_revision(request.shop_revision())?;
        let descr = Self::stock_descr(request.item())?;

        let cost = self.item_cost(descr, request.count(), request.gold_for_credits())?;
        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(cost)

    }

    /// What this many of a stock item cost, in credits and gold. An item priced in gold
    /// costs credits instead at the shop's exchange rate if `gold_for_credits`, for the
    /// shells and equipment the shop lets be bought so (its
    /// `isEnabledBuyingGoldShellsForCredits` and `isEnabledBuyingGoldEqsForCredits` are
    /// on), as `Shell._getAltPrice` does, from decompiled source.
    fn item_cost(&self, descr: IntCompactDescr, count: i64, gold_for_credits: bool) -> Result<PurchasePlan, Refusal> {

        if !(1..=MAX_ITEM_COUNT).contains(&count) {
            return Err(Refusal::WrongArgs("the count is out of range"));
        }

        let price = self.item_prices.get(&descr)
            .filter(|_| !self.items_not_in_shop.contains(&descr))
            .ok_or(Refusal::WrongArgs("the shop does not sell the item"))?;

        let alt_priced = descr.item_type == ItemType::Shell || descr.item_type == ItemType::Equipment;
        let for_credits = gold_for_credits && alt_priced;

        let one = match price.currency {
            "credits" => PurchasePlan { credits: price.amount, gold: 0 },
            "gold" if for_credits => PurchasePlan { credits: price.amount.saturating_mul(shop::EXCHANGE_RATE_FOR_SHELLS_AND_EQS), gold: 0 },
            "gold" => PurchasePlan { credits: 0, gold: price.amount },
            _ => return Err(Refusal::WrongArgs("the item is not sold for credits or gold")),
        };

        Ok(PurchasePlan {
            credits: one.credits.saturating_mul(count),
            gold: one.gold.saturating_mul(count),
        })

    }

    /// Sell items of the stock, `CMD_SELL_ITEM`, and give the diff of the account's sync it
    /// makes if they were sold: their count in the stock, and the credits. Only the stock
    /// is for sale, not what vehicles carry.
    pub fn sell_item(&mut self, request: &SellItemRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let credits = match self.item_sale_credits(request) {
            Ok(credits) => credits,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let sold = [(request.item(), -request.count())];
        if let Err(refusal) = self.state.change_stock(credits, 0, &sold)? {
            return Ok(Err(refusal));
        }

        Ok(Ok(self.stock_diff(InventoryTables::new(), &[request.item()])))

    }

    /// The credits selling items brings, if the item is one the stock may hold, of the
    /// type the client says and priced: the shop's sell price factor of what it costs,
    /// gold counted at the exchange rate, rounded up for each item, as `Shop.getSellPrice`
    /// does, from decompiled source.
    fn item_sale_credits(&self, request: &SellItemRequest) -> Result<i64, Refusal> {

        Self::check_shop_revision(request.shop_revision())?;
        let descr = Self::stock_descr(request.item())?;

        if descr.item_type != request.item_type() {
            return Err(Refusal::WrongArgs("the item is not of that type"));
        }
        if request.count() > MAX_ITEM_COUNT {
            return Err(Refusal::WrongArgs("the count is out of range"));
        }

        let price = self.item_prices.get(&descr).ok_or(Refusal::WrongArgs("the item has no price"))?;
        let credits_price = match price.currency {
            "credits" => price.amount,
            "gold" => price.amount.saturating_mul(shop::EXCHANGE_RATE_FOR_SHELLS_AND_EQS),
            _ => return Err(Refusal::WrongArgs("the item is not priced in credits or gold")),
        };

        let sale_price = (shop::SELL_PRICE_FACTOR * credits_price as f64).ceil() as i64;

        Ok(sale_price.saturating_mul(request.count()))

    }

    // -- Styling --

    /// Put outfits on a vehicle, `CMD_VEH_APPLY_OUTFIT`, and give the diff of the account's
    /// sync it makes if they were put on: the outfits, the customization items, the items the
    /// vehicle wears, and the balances. The items an outfit wears that the vehicle did not wear
    /// are taken from those the account owns, bound to the vehicle first, and bought if it has
    /// too few; those it no longer wears go back to the account. All of it or nothing: with too
    /// little money nothing changes.
    pub fn apply_outfit(&mut self, request: &ApplyOutfitRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.outfit_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let changed = self.state.change_styling(-plan.cost.credits, -plan.cost.gold, &plan.item_changes, plan.vehicle, &plan.outfit_changes)?;
        if let Err(refusal) = changed {
            return Ok(Err(refusal));
        }

        let touched = StylingTouch {
            vehicle: plan.vehicle,
            seasons: plan.outfit_changes.iter().map(|change| change.0).collect(),
            worn_before: plan.worn_before,
            ..StylingTouch::of_items(&plan.item_changes)
        };

        Ok(Ok(self.styling_diff(&touched)))

    }

    /// What putting these outfits on a vehicle changes and costs, if the vehicle is one of
    /// the account's and the outfits wear only items the game has, those it must buy being for
    /// sale and affordable.
    fn outfit_plan(&self, request: &ApplyOutfitRequest) -> Result<OutfitPlan, Refusal> {

        let vehicle = self.vehicle_type(request.vehicle()).ok_or(Refusal::WrongArgs("no such vehicle"))?;

        let mut outfits = self.vehicle_outfit_models(vehicle);
        let worn_before = self.worn_by(&outfits).unwrap_or_default();

        let mut outfit_changes = Vec::new();
        for requested in request.outfits() {
            if requested.outfit().is_empty() {
                outfits.remove(&requested.season());
                outfit_changes.push((requested.season(), None));
            } else {
                outfits.insert(requested.season(), requested.outfit().clone());
                outfit_changes.push((requested.season(), Some(requested.bytes().to_vec())));
            }
        }

        let worn_after = self.worn_by(&outfits).map_err(|e| Refusal::WrongArgs(e.reason()))?;

        let mut cost = PurchasePlan { credits: 0, gold: 0 };
        let mut item_changes = Vec::new();

        let items = worn_before.keys().chain(worn_after.keys()).copied().collect::<BTreeSet<_>>();
        for item in items {

            let change = worn_after.get(&item).copied().unwrap_or(0) - worn_before.get(&item).copied().unwrap_or(0);

            if change > 0 {
                self.wear_items(item, change, vehicle, &mut cost, &mut item_changes)?;
            } else if change < 0 {
                item_changes.push((item, self.customization_key(item, vehicle), -change));
            }

        }

        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(OutfitPlan {
            vehicle,
            cost,
            item_changes,
            outfit_changes,
            worn_before,
        })

    }

    /// The type descriptor of the vehicle of this inventory id, if the account has it.
    fn vehicle_type(&self, vehicle_id: i64) -> Option<i64> {
        Some(self.vehicle(vehicle_id)?.descr.int_descr().to_int())
    }

    /// The outfits the vehicle of this type descriptor wears, by season, read from the bytes
    /// the account keeps: an outfit that no longer reads is left out.
    fn vehicle_outfit_models(&self, vehicle: i64) -> BTreeMap<SeasonType, Outfit> {
        self.state.vehicle_outfits(vehicle)
            .filter_map(|(season, bytes)| Some((season, Outfit::parse(bytes).ok()?)))
            .collect()
    }

    /// The items a vehicle wears in these outfits that the account is charged for, how many of
    /// each, by integer descriptor: a style is one item, worn in every season it is in, and
    /// the parts a season's outfit changes over it are items of their own, see
    /// [`Outfit::worn_parts`].
    fn worn_by(&self, outfits: &BTreeMap<SeasonType, Outfit>) -> Result<BTreeMap<i64, i64>, OutfitError> {

        let mut counts = BTreeMap::new();
        let mut styles = BTreeSet::new();

        for (season, outfit) in outfits {

            let style = if styles.insert(outfit.style_id()) { outfit.worn_style(&self.customization)? } else { BTreeMap::new() };
            let parts = outfit.worn_parts(&self.customization, *season)?;

            for (item, count) in style.into_iter().chain(parts) {
                *counts.entry(item).or_insert(0) += count;
            }

        }

        Ok(counts)

    }

    /// Provide this many more of an item to a vehicle that wears it: those the account owns
    /// bound to the vehicle, then unbound, are taken (added to the changes as negative), and the
    /// rest is bought, added to the cost.
    fn wear_items(&self, item: i64, count: i64, vehicle: i64, cost: &mut PurchasePlan, item_changes: &mut Vec<(i64, i64, i64)>) -> Result<(), Refusal> {

        let from_bound = count.min(self.state.customization_count(item, vehicle));
        let from_unbound = (count - from_bound).min(self.state.customization_count(item, UNBOUND_VEHICLE_KEY));
        let to_buy = count - from_bound - from_unbound;

        if from_bound > 0 {
            item_changes.push((item, vehicle, -from_bound));
        }
        if from_unbound > 0 {
            item_changes.push((item, UNBOUND_VEHICLE_KEY, -from_unbound));
        }

        if to_buy > 0 {
            let price = self.customization_cost(item, to_buy)?;
            cost.credits = cost.credits.saturating_add(price.credits);
            cost.gold = cost.gold.saturating_add(price.gold);
        }

        Ok(())

    }

    /// What this many of a customization item cost: it must be one the game has, priced in
    /// credits or gold, and for sale.
    fn customization_cost(&self, item: i64, count: i64) -> Result<PurchasePlan, Refusal> {

        if !(1..=MAX_ITEM_COUNT).contains(&count) {
            return Err(Refusal::WrongArgs("the count is out of range"));
        }

        let def = self.customization_item(item)?;
        if def.not_in_shop() {
            return Err(Refusal::Failure("the item is not for sale"));
        }

        let price = def.price().ok_or(Refusal::WrongArgs("the item has no price"))?;

        match price.currency {
            "credits" => Ok(PurchasePlan { credits: price.amount.saturating_mul(count), gold: 0 }),
            "gold" => Ok(PurchasePlan { credits: 0, gold: price.amount.saturating_mul(count) }),
            _ => Err(Refusal::WrongArgs("the item is not sold for credits or gold")),
        }

    }

    /// The definition of a customization item of this integer descriptor, if the game has it.
    fn customization_item(&self, item: i64) -> Result<&CustomizationItemDef, Refusal> {
        IntCompactDescr::from_int(item)
            .and_then(|descr| self.customization.item(descr))
            .ok_or(Refusal::WrongArgs("the game has no such item"))
    }

    /// The vehicle key an item the vehicle stops wearing goes back to the account under: the
    /// vehicle's, for an item bought for one vehicle, else no vehicle's.
    fn customization_key(&self, item: i64, vehicle: i64) -> i64 {
        match self.customization_item(item) {
            Ok(def) if def.vehicle_bound() => vehicle,
            _ => UNBOUND_VEHICLE_KEY,
        }
    }

    /// The diff of the account's sync of a change of the customization: the counts it
    /// touched, the outfits of its vehicle and what that vehicle wears now, and the
    /// balances. A count or an outfit that is gone is `None`, which the client forgets.
    fn styling_diff(&self, touched: &StylingTouch) -> Vec<(&'static str, Value)> {

        let items = nested_table(touched.items.iter().map(|&(item, vehicle_key)| {
            let count = self.state.customization_count(item, vehicle_key);
            (item, vehicle_key, if count > 0 { Value::from(count) } else { Value::None })
        }));

        let mut table = BTreeMap::from([(Value::from(CUSTOMIZATION_ITEMS), items)]);

        if touched.vehicle != UNBOUND_VEHICLE_KEY {
            table.insert(Value::from(CUSTOMIZATION_OUTFITS), self.outfits_diff(touched));
            table.insert(Value::from(CUSTOMIZATION_DRESSED), self.dressed_diff(touched));
        }

        let inventory = Value::Dict(BTreeMap::from([(Value::from(ItemType::Customization as i64), Value::Dict(table))]));

        vec![
            ("inventory", inventory),
            ("stats", wgtk::pickle!({
                "credits": (self.state.credits()),
                "gold": (self.state.gold()),
            })),
        ]

    }

    /// The outfits of the touched vehicle in the touched seasons, their bytes or `None`; the
    /// vehicle's entry is `None` once it wears no outfit.
    fn outfits_diff(&self, touched: &StylingTouch) -> Value {

        let outfits = self.state.vehicle_outfits(touched.vehicle).collect::<BTreeMap<_, _>>();

        let vehicle = if outfits.is_empty() {
            Value::None
        } else {
            Value::Dict(touched.seasons.iter()
                .map(|season| (Value::from(*season as i64), outfits.get(season).map_or(Value::None, |bytes| Value::Bytes(bytes.to_vec()))))
                .collect())
        };

        Value::Dict(BTreeMap::from([(Value::from(touched.vehicle), vehicle)]))

    }

    /// What the touched vehicle wears now of each item it wore before or wears now: how many, or
    /// `None` for an item it no longer wears.
    fn dressed_diff(&self, touched: &StylingTouch) -> Value {

        let worn = self.worn_items(touched.vehicle);
        let items = touched.worn_before.keys().chain(worn.keys()).copied().collect::<BTreeSet<_>>();

        nested_table(items.into_iter().map(|item| {
            let count = worn.get(&item).map_or(Value::None, |&count| Value::from(count));
            (item, touched.vehicle, count)
        }))

    }

    /// The items the vehicle of this type descriptor wears, how many of each.
    fn worn_items(&self, vehicle: i64) -> BTreeMap<i64, i64> {
        self.worn_by(&self.vehicle_outfit_models(vehicle)).unwrap_or_default()
    }

    /// Buy customization items, `CMD_BUY_C11N_ITEMS`, and give the diff of the account's sync it
    /// makes if they were bought: their counts and the balances. An item bought for a vehicle
    /// that it stays with is bound to it, the others are the account's.
    pub fn buy_customizations(&mut self, request: &BuyCustomizationRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let vehicle = match request.vehicle() {
            0 => Ok(UNBOUND_VEHICLE_KEY),
            id => self.vehicle_type(id).ok_or(Refusal::WrongArgs("no such vehicle")),
        };

        let plan = vehicle.and_then(|vehicle| self.customization_purchase(request, vehicle));
        let plan = match plan {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let changed = self.state.change_styling(-plan.cost.credits, -plan.cost.gold, &plan.item_changes, 0, &[])?;
        if let Err(refusal) = changed {
            return Ok(Err(refusal));
        }

        Ok(Ok(self.styling_diff(&StylingTouch::of_items(&plan.item_changes))))

    }

    /// What buying these items for the vehicle of this key costs and adds, if they are for
    /// sale and the account can pay.
    fn customization_purchase(&self, request: &BuyCustomizationRequest, vehicle: i64) -> Result<OutfitPlan, Refusal> {

        let mut cost = PurchasePlan { credits: 0, gold: 0 };
        let mut item_changes = Vec::new();

        for &(descr, count) in request.items() {

            let item = descr.to_int();
            let price = self.customization_cost(item, count)?;
            cost.credits = cost.credits.saturating_add(price.credits);
            cost.gold = cost.gold.saturating_add(price.gold);

            let bound = self.customization_item(item)?.vehicle_bound();
            item_changes.push((item, if bound { vehicle } else { UNBOUND_VEHICLE_KEY }, count));

        }

        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(OutfitPlan {
            vehicle,
            cost,
            item_changes,
            outfit_changes: Vec::new(),
            worn_before: BTreeMap::new(),
        })

    }

    /// Sell customization items of the account, `CMD_SELL_C11N_ITEMS`, and give the diff of the
    /// account's sync it makes with how many were sold: as many as it asked, or as it owns if
    /// fewer, those bound to the vehicle first. Those its vehicles wear are not for sale. They
    /// sell for `ceil(sellPriceFactor x price)` credits each, gold counted at the exchange rate.
    pub fn sell_customizations(&mut self, request: &SellCustomizationRequest) -> io::Result<Result<(Vec<(&'static str, Value)>, i64), Refusal>> {

        let item = request.item().to_int();

        let sale_credits = match self.customization_sale_credits(item) {
            Ok(credits) => credits,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let owned_bound = if request.vehicle() == UNBOUND_VEHICLE_KEY { 0 } else { self.state.customization_count(item, request.vehicle()) };
        let owned_unbound = self.state.customization_count(item, UNBOUND_VEHICLE_KEY);

        let sold = request.count().min(owned_bound + owned_unbound);
        if sold == 0 {
            return Ok(Err(Refusal::Failure("the account does not have the item")));
        }

        let sold_bound = sold.min(owned_bound);
        let mut item_changes = Vec::new();
        if sold_bound > 0 {
            item_changes.push((item, request.vehicle(), -sold_bound));
        }
        if sold > sold_bound {
            item_changes.push((item, UNBOUND_VEHICLE_KEY, sold_bound - sold));
        }

        let changed = self.state.change_styling(sale_credits.saturating_mul(sold), 0, &item_changes, 0, &[])?;
        if let Err(refusal) = changed {
            return Ok(Err(refusal));
        }

        Ok(Ok((self.styling_diff(&StylingTouch::of_items(&item_changes)), sold)))

    }

    /// The credits one of this customization item sells for, as the client counts it
    /// (`Shop.getSellPrice`, `Shop.py:126-145`): the shop's sell price factor of its price,
    /// gold counted at the exchange rate, rounded up.
    fn customization_sale_credits(&self, item: i64) -> Result<i64, Refusal> {

        let price = self.customization_item(item)?.price().ok_or(Refusal::WrongArgs("the item has no price"))?;

        let credits_price = match price.currency {
            "credits" => price.amount,
            "gold" => price.amount.saturating_mul(shop::EXCHANGE_RATE),
            _ => return Err(Refusal::WrongArgs("the item is not priced in credits or gold")),
        };

        Ok((shop::SELL_PRICE_FACTOR * credits_price as f64).ceil() as i64)

    }

    /// Give the account customization items, `CMD_ADD_CUSTOMIZATION_ITEM`, for nothing, and
    /// give the diff of the account's sync it makes: bound to a vehicle type if the request
    /// names one, else the account's.
    pub fn grant_customization(&mut self, request: &GrantCustomizationRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let item = request.item().to_int();

        if let Err(refusal) = self.customization_item(item) {
            return Ok(Err(refusal));
        }
        if request.amount() > MAX_ITEM_COUNT {
            return Ok(Err(Refusal::WrongArgs("the amount is out of range")));
        }

        let item_changes = [(item, request.vehicle(), request.amount())];
        if let Err(refusal) = self.state.change_styling(0, 0, &item_changes, 0, &[])? {
            return Ok(Err(refusal));
        }

        Ok(Ok(self.styling_diff(&StylingTouch::of_items(&item_changes))))

    }

    /// The bytes of the outfits the vehicle of this inventory id wears, by season: the
    /// battle puts them on its vehicle.
    pub fn vehicle_outfits(&self, vehicle_id: i64) -> BTreeMap<SeasonType, Vec<u8>> {
        self.vehicle_type(vehicle_id).into_iter()
            .flat_map(|vehicle| self.state.vehicle_outfits(vehicle))
            .map(|(season, bytes)| (season, bytes.to_vec()))
            .collect()
    }

    /// The `inventory` table of the customization items, `CustomizationInvData`
    /// (`common/constants.py:2409-2416`): the items the account owns by type, id and vehicle
    /// key, the outfits by vehicle type descriptor and season, and the items the vehicles wear
    /// by type, id and vehicle type descriptor.
    fn customization_table(&self) -> Value {

        let items = nested_table(self.state.customization_items().map(|(item, vehicle_key, count)| (item, vehicle_key, Value::from(count))));

        let outfits = Value::Dict(self.state.outfit_vehicles()
            .map(|vehicle| {
                let seasons = self.state.vehicle_outfits(vehicle)
                    .map(|(season, bytes)| (Value::from(season as i64), Value::Bytes(bytes.to_vec())))
                    .collect();
                (Value::from(vehicle), Value::Dict(seasons))
            })
            .collect());

        let dressed = nested_table(self.state.outfit_vehicles().flat_map(|vehicle| {
            self.worn_items(vehicle).into_iter().map(move |(item, count)| (item, vehicle, Value::from(count)))
        }));

        Value::Dict(BTreeMap::from([
            (Value::from(CUSTOMIZATION_ITEMS), items),
            (Value::from(CUSTOMIZATION_OUTFITS), outfits),
            (Value::from(CUSTOMIZATION_DRESSED), dressed),
        ]))

    }

    /// Fill a vehicle with a layout of shells and of equipment, `CMD_SET_AND_FILL_LAYOUTS`
    /// and `CMD_EQUIP_SHELLS`, and give the diff of the account's sync it makes if it was
    /// filled. The shells and equipment the vehicle lacks come from the stock first, then,
    /// if the request is of the shop's (`CMD_SET_AND_FILL_LAYOUTS`), are bought; those it
    /// has too many of go back to the stock. All of it or nothing. The vehicle's setups
    /// are kept.
    pub fn fill_layouts(&mut self, request: &LayoutRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.fill_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let mut cost = PurchasePlan { credits: plan.cost.credits, gold: plan.cost.gold };
        let mut stock_changes = plan.stock_changes.clone();

        if let Some(equipment) = &plan.equipment {
            cost.credits += equipment.cost.credits;
            cost.gold += equipment.cost.gold;
            stock_changes.extend(equipment.stock_changes.iter().copied());
        }

        let mut tables = vec!["shells", "shellsLayout"];

        let vehicle = &mut self.vehicles[plan.vehicle_index];
        let mut setups = vehicle.setups.clone();
        setups.set_shells(plan.shells);

        if let Some(equipment) = plan.equipment {
            setups.set_equipment(equipment.consumables, equipment.boosters);
            tables.extend(EQUIPMENT_TABLES);
        }

        if let Err(refusal) = self.state.change_loadout(
            &vehicle.qualified_name(),
            &setups,
            -cost.credits,
            -cost.gold,
            &stock_changes,
        )? {
            return Ok(Err(refusal));
        }
        vehicle.setups = setups;

        let mut vehicle_tables = InventoryTables::new();
        self.insert_setup_tables(plan.vehicle_index, &tables, &mut vehicle_tables);

        let stock_items = stock_changes.iter().map(|&(item, _)| item).collect::<Vec<_>>();

        Ok(Ok(self.stock_diff(vehicle_tables, &stock_items)))

    }

    /// What filling a vehicle with the request's shells and equipment changes and costs, if
    /// the account may: the vehicle is its own, its gun fires the shells, they fit its
    /// gun's capacity, the equipment fits its slots and the vehicle, and it has the
    /// credits or gold for what it must buy.
    fn fill_plan(&self, request: &LayoutRequest) -> Result<FillPlan, Refusal> {

        if let Some(shop_revision) = request.shop_revision() {
            Self::check_shop_revision(shop_revision)?;
        }

        let vehicle_index = self.vehicle_index(request.vehicle()).ok_or(Refusal::WrongArgs("no such vehicle"))?;

        let mut plan = self.shells_plan(vehicle_index, request)?;
        plan.equipment = self.requested_equipment_plan(vehicle_index, request)?;

        Ok(plan)

    }

    /// What filling a vehicle with the request's shells changes and costs, if the account
    /// may, as [`Self::fill_plan`] says: without equipment.
    fn shells_plan(&self, vehicle_index: usize, request: &LayoutRequest) -> Result<FillPlan, Refusal> {

        let vehicle = &self.vehicles[vehicle_index];

        // A request of no shells leaves them as they are.
        if request.shells().is_empty() {
            return Ok(FillPlan {
                vehicle_index,
                shells: vehicle.setups.shells().to_vec(),
                cost: PurchasePlan { credits: 0, gold: 0 },
                stock_changes: Vec::new(),
                equipment: None,
            });
        }

        // How many of each shell the request wants, and which it pays with credits.
        let mut wanted_counts = BTreeMap::new();
        let mut paid_with_credits = BTreeSet::new();
        for shell in request.shells() {

            let descr = IntCompactDescr::from_int(shell.item())
                .filter(|descr| vehicle.shell_descrs.contains(descr))
                .ok_or(Refusal::WrongArgs("the gun does not fire the shell"))?;

            *wanted_counts.entry(descr.to_int()).or_insert(0i64) += shell.count();
            if shell.for_credits() {
                paid_with_credits.insert(descr.to_int());
            }

        }

        if wanted_counts.values().sum::<i64>() > i64::from(vehicle.max_ammo) {
            return Err(Refusal::Failure("more shells than the gun holds"));
        }

        let shells = request.shells().iter()
            .filter_map(|shell| wanted_counts.remove(&shell.item()).map(|count| [shell.item(), count]))
            .flatten()
            .collect();
        let mut setups = vehicle.setups.clone();
        setups.set_shells(shells);

        let mut cost = PurchasePlan { credits: 0, gold: 0 };
        let mut stock_changes = Vec::new();

        for (shell, change) in vehicle.setups.reservation_changes(&setups) {
            if change < 0 {
                stock_changes.push((shell, -change));
            } else {

                let from_stock = change.min(self.state.item_count(shell));
                let to_buy = change - from_stock;
                stock_changes.push((shell, -from_stock));

                if to_buy > 0 {
                    let part = self.shells_to_buy_cost(request, shell, to_buy, paid_with_credits.contains(&shell))?;
                    cost.credits += part.credits;
                    cost.gold += part.gold;
                }

            }

        }

        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(FillPlan {
            vehicle_index,
            shells: setups.shells().to_vec(),
            cost,
            stock_changes,
            equipment: None,
        })

    }

    /// What buying this many of a shell costs for a request that fills a vehicle, which only
    /// a request of the shop may do.
    fn shells_to_buy_cost(&self, request: &LayoutRequest, shell: i64, count: i64, gold_for_credits: bool) -> Result<PurchasePlan, Refusal> {

        if request.shop_revision().is_none() {
            return Err(Refusal::Failure("not enough shells in the stock"));
        }

        let descr = IntCompactDescr::from_int(shell).ok_or(Refusal::WrongArgs("not a shell"))?;

        self.item_cost(descr, count, gold_for_credits)

    }

    /// Turn one of a vehicle's settings on or off, `CMD_VEH_SETTINGS`, and give the diff of
    /// the account's sync it makes if it was a known setting of a vehicle the account has.
    /// The setting is kept.
    pub fn change_vehicle_setting(&mut self, request: &VehicleSettingRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let Some(vehicle_index) = self.vehicle_index(request.vehicle()) else {
            return Ok(Err(Refusal::WrongArgs("no such vehicle")));
        };

        let vehicle = &mut self.vehicles[vehicle_index];
        let mut setups = vehicle.setups.clone();
        if !setups.set_setting(request.setting(), request.enabled()) {
            return Ok(Err(Refusal::WrongArgs("not a vehicle setting")));
        }

        self.state.set_vehicle_setups(&vehicle.qualified_name(), &setups)?;
        vehicle.setups = setups;

        let mut vehicle_tables = InventoryTables::new();
        self.insert_setup_tables(vehicle_index, &["settings"], &mut vehicle_tables);

        Ok(Ok(vec![("inventory", self.inventory_diff(vehicle_tables, &[]))]))

    }

    // -- Equipment and battle boosters --

    /// Set a vehicle's consumables and battle boosters, `CMD_EQUIP_EQS`, and give the diff
    /// of the account's sync it makes if they were set. The request is the whole layout:
    /// what the vehicle gains comes from the stock, which can't be made up, and what it
    /// loses goes back to it.
    pub fn equip_equipments(&mut self, request: &EquipmentRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.equip_equipments_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        self.keep_equipment(plan)

    }

    /// What setting the request's equipment changes, if the account may.
    fn equip_equipments_plan(&self, request: &EquipmentRequest) -> Result<EquipmentPlan, Refusal> {

        let vehicle_index = self.vehicle_index(request.vehicle()).ok_or(Refusal::WrongArgs("no such vehicle"))?;

        self.equipment_plan(vehicle_index, request.layout(), &BTreeSet::new(), false)

    }

    /// What it takes to give a vehicle this whole equipment layout, its consumables then
    /// its battle boosters, if the account may: the layout fits the vehicle's slots, the
    /// equipment fits the slots, the vehicle and each other, and the stock, and if `buy`
    /// the shop, give what the vehicle gains, at the price of its own currency, or credits
    /// for those `paid_with_credits`.
    fn equipment_plan(&self, vehicle_index: usize, layout: &[i64], paid_with_credits: &BTreeSet<i64>, buy: bool) -> Result<EquipmentPlan, Refusal> {

        let vehicle = &self.vehicles[vehicle_index];
        let consumable_slots = vehicle.slots.equipment_slots();

        if layout.len() != consumable_slots + vehicle.slots.booster_slots() {
            return Err(Refusal::WrongArgs("the layout does not fit the slots"));
        }

        self.fitting.check_equipment(&vehicle.slots, &layout[..consumable_slots], &layout[consumable_slots..])?;

        let consumables = layout[..consumable_slots].to_vec();
        let boosters = layout[consumable_slots..].to_vec();
        let mut setups = vehicle.setups.clone();
        setups.set_equipment(consumables.clone(), boosters.clone());

        let mut cost = PurchasePlan { credits: 0, gold: 0 };
        let mut stock_changes = Vec::new();

        for (item, change) in vehicle.setups.reservation_changes(&setups) {
            if change < 0 {
                stock_changes.push((item, -change));
            } else {

                let from_stock = change.min(self.state.item_count(item));
                let to_buy = change - from_stock;
                stock_changes.push((item, -from_stock));

                if to_buy > 0 {
                    let part = self.items_to_buy_cost(buy, item, to_buy, paid_with_credits.contains(&item))?;
                    cost.credits += part.credits;
                    cost.gold += part.gold;
                }

            }

        }

        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(EquipmentPlan {
            vehicle_index,
            consumables,
            boosters,
            cost,
            stock_changes,
        })

    }

    /// What buying this many of an item a plan lacks costs, if the plan may buy at all.
    fn items_to_buy_cost(&self, buy: bool, item: i64, count: i64, gold_for_credits: bool) -> Result<PurchasePlan, Refusal> {

        if !buy {
            return Err(Refusal::Failure("not enough items in the stock"));
        }

        let descr = IntCompactDescr::from_int(item).ok_or(Refusal::WrongArgs("not an item"))?;

        self.item_cost(descr, count, gold_for_credits)

    }

    /// The equipment plan of a request that fills a vehicle, if it has an equipment layout.
    fn requested_equipment_plan(&self, vehicle_index: usize, request: &LayoutRequest) -> Result<Option<EquipmentPlan>, Refusal> {

        let slots = request.equipment_slots()?;
        if slots.is_empty() {
            return Ok(None);
        }

        let equipment_types = [EquipmentType::Regular as i64, EquipmentType::BattleBoosters as i64];
        if !equipment_types.contains(&request.equipment_type()) {
            return Err(Refusal::WrongArgs("not an equipment type the vehicle holds"));
        }

        let mut layout = slots.iter().map(EquipmentSlot::item).collect::<Vec<_>>();
        let vehicle = &self.vehicles[vehicle_index];
        // The client's Auto Fill sends only consumables (`processors/vehicle.py:1096-1123`).
        if request.equipment_type() == EquipmentType::Regular as i64 && layout.len() == vehicle.slots.equipment_slots() {
            layout.extend(Self::padded(vehicle.setups.boosters(), vehicle.slots.booster_slots()));
        }
        let paid_with_credits = slots.iter()
            .filter(|slot| slot.for_credits())
            .map(EquipmentSlot::item)
            .collect();

        let buy = request.shop_revision().is_some();

        self.equipment_plan(vehicle_index, &layout, &paid_with_credits, buy).map(Some)

    }

    /// Grant an equipment plan: charge it, change the stock, keep the vehicle's equipment,
    /// and give the diff of the account's sync.
    fn keep_equipment(&mut self, plan: EquipmentPlan) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let vehicle = &mut self.vehicles[plan.vehicle_index];
        let mut setups = vehicle.setups.clone();
        setups.set_equipment(plan.consumables, plan.boosters);
        if let Err(refusal) = self.state.change_loadout(
            &vehicle.qualified_name(),
            &setups,
            -plan.cost.credits,
            -plan.cost.gold,
            &plan.stock_changes,
        )? {
            return Ok(Err(refusal));
        }
        vehicle.setups = setups;

        let mut vehicle_tables = InventoryTables::new();
        self.insert_setup_tables(plan.vehicle_index, &EQUIPMENT_TABLES, &mut vehicle_tables);

        let stock_items = plan.stock_changes.iter().map(|&(item, _)| item).collect::<Vec<_>>();

        Ok(Ok(self.stock_diff(vehicle_tables, &stock_items)))

    }

    // -- Optional devices --

    /// Install an optional device in a slot of a vehicle, or take the slot's off,
    /// `CMD_EQUIP_OPTDEV`, and give the diff of the account's sync it makes if it was done.
    /// A device comes from the stock; one taken off goes back to it if it can be taken off,
    /// else it is destroyed, unless the client pays to take it off, which the account
    /// can do in gold but not in the crystal and equipment coin it does not have.
    pub fn equip_optional_device(&mut self, request: &DeviceRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.equip_optional_device_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        self.keep_devices(plan)

    }

    /// What the request to install or take off a device changes and costs, if the account
    /// may: the vehicle is its own, the slot is one of its, and the device may be installed
    /// there, as `mayInstallOptionalDevice` says.
    fn equip_optional_device_plan(&self, request: &DeviceRequest) -> Result<DevicePlan, Refusal> {

        Self::check_shop_revision(request.shop_revision())?;

        let vehicle_index = self.vehicle_index(request.vehicle()).ok_or(Refusal::WrongArgs("no such vehicle"))?;
        let vehicle = &self.vehicles[vehicle_index];

        if request.demount_kit() {
            return Err(Refusal::Failure("the account has no demount kits"));
        }

        let slot = usize::try_from(request.slot()).ok()
            .filter(|&slot| slot < vehicle.slots.device_slots())
            .ok_or(Refusal::WrongArgs("no such slot"))?;

        let mut devices = Self::padded(vehicle.setups.devices(), vehicle.slots.device_slots());

        if request.device() == 0 {

            if devices[slot] == 0 {
                return Err(Refusal::Failure("the slot has no device"));
            }

            devices[slot] = 0;

        } else {
            self.fitting.check_device_install(&vehicle.slots, &devices, request.device(), slot)?;
            devices[slot] = request.device();
        }

        self.device_plan(vehicle_index, devices, false, request.paid_removal())

    }

    /// Set all the optional devices of a vehicle, `CMD_EQUIP_OPT_DEVS_SEQUENCE`, the client's
    /// "apply the layout", and give the diff of the account's sync it makes if they were
    /// set. The devices the vehicle lacks come from the stock, or are bought; those it loses
    /// go back to the stock, or are destroyed if they can't be taken off. All of it or
    /// nothing.
    pub fn equip_opt_devs_sequence(&mut self, request: &DeviceSequenceRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let plan = match self.equip_opt_devs_sequence_plan(request) {
            Ok(plan) => plan,
            Err(refusal) => return Ok(Err(refusal)),
        };

        self.keep_devices(plan)

    }

    /// What the request's layout of devices changes and costs, if the account may: the
    /// vehicle is its own and the layout fits it, as `mayInstallOptDevsSequence` says.
    fn equip_opt_devs_sequence_plan(&self, request: &DeviceSequenceRequest) -> Result<DevicePlan, Refusal> {

        Self::check_shop_revision(request.shop_revision())?;

        let vehicle_index = self.vehicle_index(request.vehicle()).ok_or(Refusal::WrongArgs("no such vehicle"))?;
        let vehicle = &self.vehicles[vehicle_index];

        self.fitting.check_devices_sequence(&vehicle.slots, request.devices())?;

        let devices = Self::padded(request.devices(), vehicle.slots.device_slots());

        self.device_plan(vehicle_index, devices, true, false)

    }

    /// What it takes to give a vehicle this whole layout of optional devices, one per slot,
    /// which fits it: each device it gains comes from the stock, or, if `buy`, is bought at
    /// its price; each it loses goes back to the stock if it can be taken off, or, if
    /// `paid_removal`, is taken off and paid for, else is destroyed.
    fn device_plan(&self, vehicle_index: usize, devices: Vec<i64>, buy: bool, paid_removal: bool) -> Result<DevicePlan, Refusal> {

        let vehicle = &self.vehicles[vehicle_index];

        let mut setups = vehicle.setups.clone();
        setups.set_devices(devices.clone());

        let mut cost = PurchasePlan { credits: 0, gold: 0 };
        let mut stock_changes = Vec::new();

        for (item, change) in vehicle.setups.reservation_changes(&setups) {
            if change < 0 {

                let device = self.fitting.device(item)?;
                if device.removable() {
                    stock_changes.push((item, -change));
                } else if paid_removal {
                    match RemovalCost::of(device) {
                        RemovalCost::Gold(gold) => cost.gold += gold * -change,
                        RemovalCost::Crystal(_) => return Err(Refusal::Failure("not enough crystal to take the device off")),
                        RemovalCost::EquipCoin(_) => return Err(Refusal::Failure("not enough equipment coin to take the device off")),
                    }
                    stock_changes.push((item, -change));
                }

            } else {

                let from_stock = change.min(self.state.item_count(item));
                if from_stock > 0 {
                    stock_changes.push((item, -from_stock));
                }
                let to_buy = change - from_stock;
                if to_buy > 0 {
                    let part = self.items_to_buy_cost(buy, item, to_buy, false)?;
                    cost.credits += part.credits;
                    cost.gold += part.gold;
                }

            }

        }

        if cost.credits > self.state.credits() || cost.gold > self.state.gold() {
            return Err(Refusal::Failure("not enough money"));
        }

        Ok(DevicePlan { vehicle_index, devices, cost, stock_changes })

    }

    /// Grant a device plan: charge it, change the stock, keep the vehicle's devices, and
    /// give the diff of the account's sync.
    fn keep_devices(&mut self, plan: DevicePlan) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let vehicle = &mut self.vehicles[plan.vehicle_index];
        let mut setups = vehicle.setups.clone();
        setups.set_devices(plan.devices);
        if let Err(refusal) = self.state.change_loadout(
            &vehicle.qualified_name(),
            &setups,
            -plan.cost.credits,
            -plan.cost.gold,
            &plan.stock_changes,
        )? {
            return Ok(Err(refusal));
        }
        vehicle.setups = setups;

        let mut vehicle_tables = InventoryTables::new();
        self.insert_setup_tables(plan.vehicle_index, &DEVICE_TABLES, &mut vehicle_tables);

        let stock_items = plan.stock_changes.iter().map(|&(item, _)| item).collect::<Vec<_>>();

        Ok(Ok(self.stock_diff(vehicle_tables, &stock_items)))

    }

    // -- Buying and fitting one item --

    /// Buy one equipment or optional device and fit it to a slot of a vehicle,
    /// `CMD_BUY_AND_EQUIP_ITEM`, and give the diff of the account's sync it makes if it was
    /// done. The stock's item is used if there is one. What the slot held goes back to the
    /// stock, or is destroyed; the equipment that can't go with the new one leaves too.
    pub fn buy_and_equip_item(&mut self, request: &BuyAndEquipRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        if let Err(refusal) = Self::check_shop_revision(request.shop_revision()) {
            return Ok(Err(refusal));
        }

        let Some(vehicle_index) = self.vehicle_index(request.vehicle()) else {
            return Ok(Err(Refusal::WrongArgs("no such vehicle")));
        };

        let item_type = IntCompactDescr::from_int(request.item()).map(|descr| descr.item_type);

        match item_type {
            Some(ItemType::Equipment) => {
                match self.buy_and_equip_equipment_plan(vehicle_index, request) {
                    Ok(plan) => self.keep_equipment(plan),
                    Err(refusal) => Ok(Err(refusal)),
                }
            }
            Some(ItemType::OptionalDevice) => {
                match self.buy_and_equip_device_plan(vehicle_index, request) {
                    Ok(plan) => self.keep_devices(plan),
                    Err(refusal) => Ok(Err(refusal)),
                }
            }
            _ => Ok(Err(Refusal::WrongArgs("only equipment and optional devices are fitted"))),
        }

    }

    /// What buying and fitting an equipment changes and costs: the whole layout with it in
    /// its slot of consumables and battle boosters, and the consumables that can't go with it
    /// out.
    fn buy_and_equip_equipment_plan(&self, vehicle_index: usize, request: &BuyAndEquipRequest) -> Result<EquipmentPlan, Refusal> {

        let vehicle = &self.vehicles[vehicle_index];
        let consumable_slots = vehicle.slots.equipment_slots();

        let slot = usize::try_from(request.slot()).ok()
            .filter(|&slot| slot < consumable_slots + vehicle.slots.booster_slots())
            .ok_or(Refusal::WrongArgs("no such slot"))?;

        let mut layout = Self::padded(vehicle.setups.eqs(), consumable_slots);
        layout.extend(Self::padded(vehicle.setups.boosters(), vehicle.slots.booster_slots()));

        if slot < consumable_slots {
            for conflict in self.fitting.conflicting_consumables(&layout[..consumable_slots], request.item())? {
                layout[conflict] = 0;
            }
        }

        layout[slot] = request.item();

        self.equipment_plan(vehicle_index, &layout, &BTreeSet::new(), true)

    }

    /// What buying and fitting an optional device changes and costs, see
    /// [`Self::equip_optional_device_plan`], the device bought if the stock has none.
    fn buy_and_equip_device_plan(&self, vehicle_index: usize, request: &BuyAndEquipRequest) -> Result<DevicePlan, Refusal> {

        let vehicle = &self.vehicles[vehicle_index];

        let slot = usize::try_from(request.slot()).ok()
            .filter(|&slot| slot < vehicle.slots.device_slots())
            .ok_or(Refusal::WrongArgs("no such slot"))?;

        let mut devices = Self::padded(vehicle.setups.devices(), vehicle.slots.device_slots());

        self.fitting.check_device_install(&vehicle.slots, &devices, request.item(), slot)?;
        devices[slot] = request.item();

        self.device_plan(vehicle_index, devices, true, request.paid_removal())

    }

    // -- Switching setups --

    /// Switch a group of a vehicle's setups to another setup, `CMD_SWITCH_LAYOUT`, and give
    /// the diff of the account's sync it makes if it was switched: the setups the vehicle
    /// is on, and what it carries on the new one, which the equipment, devices and shells
    /// commands then change. The vehicle must be one that has setups to switch, see
    /// [`Self::with_setup_switching`]. The setup is kept.
    pub fn switch_layout(&mut self, request: &SwitchLayoutRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let vehicle_index = match self.switchable_vehicle(request.vehicle(), request.group()) {
            Ok(vehicle_index) => vehicle_index,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let vehicle = &mut self.vehicles[vehicle_index];
        let mut setups = vehicle.setups.clone();
        setups.switch_setup(request.group(), request.layout());
        self.state.set_vehicle_setups(&vehicle.qualified_name(), &setups)?;
        vehicle.setups = setups;

        let mut vehicle_tables = InventoryTables::new();
        self.insert_setup_tables(vehicle_index, &SWITCH_TABLES, &mut vehicle_tables);

        Ok(Ok(vec![("inventory", self.inventory_diff(vehicle_tables, &[]))]))

    }

    /// Toggle whether a group of a vehicle's setups may be switched before a battle,
    /// `CMD_TOGGLE_SWITCH_LAYOUT`, and give the diff of the account's sync it makes if it
    /// was toggled: the vehicle's `postProgression`, whose disabled switches the client
    /// reads. The vehicle must be one that has setups to switch, see
    /// [`Self::switch_layout`]. The switch is kept.
    pub fn toggle_switch_layout(&mut self, request: &ToggleSwitchRequest) -> io::Result<Result<Vec<(&'static str, Value)>, Refusal>> {

        let vehicle_index = match self.switchable_vehicle(request.vehicle(), request.group()) {
            Ok(vehicle_index) => vehicle_index,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let vehicle = &mut self.vehicles[vehicle_index];
        let mut setups = vehicle.setups.clone();
        setups.toggle_switch(request.group());
        self.state.set_vehicle_setups(&vehicle.qualified_name(), &setups)?;
        vehicle.setups = setups;

        let vehicle = &self.vehicles[vehicle_index];
        let mut vehicle_tables = InventoryTables::new();
        vehicle_tables.entry("postProgression")
            .or_default()
            .insert(Value::from(vehicle.descr.int_descr().to_int()), self.post_progression_row(vehicle));

        Ok(Ok(vec![("inventory", self.inventory_diff(vehicle_tables, &[]))]))

    }

    /// The index in the account's vehicles of the vehicle of this inventory id, if the
    /// client may switch this group of its setups: it has such a vehicle, and the vehicle
    /// has the feature that switches them.
    fn switchable_vehicle(&self, vehicle_id: i64, group: SetupGroup) -> Result<usize, Refusal> {

        let vehicle_index = self.vehicle_index(vehicle_id).ok_or(Refusal::WrongArgs("no such vehicle"))?;

        if !self.has_setup_switch(&self.vehicles[vehicle_index], group) {
            return Err(Refusal::Failure("the vehicle has no setups to switch"));
        }

        Ok(vehicle_index)

    }

    /// Whether this vehicle has the feature that switches this group of setups: setup
    /// switching is on, the vehicle has a post-progression tree, and the game defines the
    /// feature.
    fn has_setup_switch(&self, vehicle: &GarageVehicle, group: SetupGroup) -> bool {
        self.setup_feature(vehicle, group).is_some()
    }

    /// The enabled feature id that lets this vehicle switch a group.
    fn setup_feature(&self, vehicle: &GarageVehicle, group: SetupGroup) -> Option<i64> {
        if !self.setup_switching || !vehicle.has_post_progression_tree {
            return None;
        }
        self.post_progression_defs.feature_id(group.feature())
    }

    /// The setup-switch features the battle client reads from `Vehicle.vehPostProgression`
    /// (decompiled `scripts/client/Vehicle.py:855-858`), by group.
    pub fn battle_setup_features(&self, vehicle: &GarageVehicle) -> BTreeMap<SetupGroup, i32> {
        SetupGroup::ALL.into_iter()
            .filter_map(|group| {
                let feature = self.setup_feature(vehicle, group)?;
                Some((group, PostProgressionDefs::feature_action(feature)))
            })
            .collect()
    }

    /// The `postProgression` entry of a vehicle, its type's `[unlocks, pairs, features,
    /// disabled switches]`, from decompiled source, `common/post_progression_common.py:241-249`
    /// and `:366-371`: nothing researched, the features that switch the setups it has, and
    /// the groups whose switch is disabled.
    fn post_progression_row(&self, vehicle: &GarageVehicle) -> Value {

        let features = SetupGroup::ALL.into_iter()
            .filter_map(|group| self.setup_feature(vehicle, group))
            .map(Value::from)
            .collect();

        Value::List(vec![
            Value::Set(BTreeSet::new()),
            Value::Dict(BTreeMap::new()),
            Value::Set(features),
            Value::List(vehicle.setups.disabled_switches().iter().map(|group| Value::from(group.wire())).collect()),
        ])

    }

    /// The inventory's `postProgression` table: the entry of each vehicle that has any
    /// feature, by the descriptor of its type.
    fn post_progression_table(&self) -> BTreeMap<Value, Value> {
        self.vehicles.iter()
            .filter(|vehicle| self.has_setup_features(vehicle))
            .map(|vehicle| (Value::from(vehicle.descr.int_descr().to_int()), self.post_progression_row(vehicle)))
            .collect()
    }

    /// Whether this vehicle has the feature that switches any group of setups.
    fn has_setup_features(&self, vehicle: &GarageVehicle) -> bool {
        SetupGroup::ALL.into_iter().any(|group| self.has_setup_switch(vehicle, group))
    }

    /// These `stats` of a diff with the elite vehicles too, if setup switching is on: the
    /// client adds them to those it knows, whether a research or a purchase made one.
    fn with_elite_vehicles(&self, mut stats: Value) -> Value {

        if let (true, Value::Dict(entries)) = (self.setup_switching, &mut stats) {
            entries.insert(Value::from("eliteVehicles"), Value::Set(self.elite_vehicles()));
        }

        stats

    }

    /// The vehicles the account has that are elite, by integer descriptor: those whose next
    /// vehicles of the tech tree it has all unlocked, as the client reads the `eliteVehicles`
    /// of the account's stats (`Vehicle.py:371`, from decompiled source), which the client
    /// needs from a vehicle for its post-progression and so for switching its setups
    /// (`PostProgressionAvailability.VEH_NOT_ELITE`). None while setup switching is off.
    fn elite_vehicles(&self) -> BTreeSet<Value> {

        if !self.setup_switching {
            return BTreeSet::new();
        }

        let unlocks = self.unlocks();

        self.vehicles.iter()
            .map(|vehicle| vehicle.descr.int_descr())
            .filter(|&descr| {
                self.tech_tree.vehicle(descr)
                    .into_iter()
                    .flat_map(|tree_vehicle| tree_vehicle.next_vehicles())
                    .all(|next| unlocks.contains(&next.to_int()))
            })
            .map(|descr| Value::from(descr.to_int()))
            .collect()

    }

    /// The items of a layout, with `0` for each slot up to this count it leaves empty.
    fn padded(items: &[i64], count: usize) -> Vec<i64> {

        let mut padded = items.to_vec();
        padded.resize(count, 0);

        padded

    }

    /// The index in the account's vehicles of the vehicle of this inventory id, if it has it.
    fn vehicle_index(&self, vehicle_id: i64) -> Option<usize> {
        usize::try_from(vehicle_id).ok()?.checked_sub(1).filter(|&index| index < self.vehicles.len())
    }

    /// Add these inventory tables of a vehicle, by its index, among those of its setups
    /// that change with what it carries.
    fn insert_setup_tables(&self, vehicle_index: usize, tables: &[&str], into: &mut InventoryTables) {

        let id = Value::from(vehicle_index as i64 + 1);

        for (table, value) in self.vehicles[vehicle_index].setup_tables() {
            if tables.contains(&table) {
                into.entry(table).or_default().insert(id.clone(), value);
            }
        }

    }

    /// The diff of the account's sync of a change of the stock: the vehicles' tables it
    /// changed, the new count of each of the stock's items it touched, and the balances.
    fn stock_diff(&self, vehicle_tables: InventoryTables, stock_items: &[i64]) -> Vec<(&'static str, Value)> {
        vec![
            ("inventory", self.inventory_diff(vehicle_tables, stock_items)),
            ("stats", wgtk::pickle!({
                "credits": (self.state.credits()),
                "gold": (self.state.gold()),
            })),
        ]
    }

    /// The `inventory` of a diff: these tables of vehicles, then the new count of each of these
    /// stock items by integer descriptor, `None` for those the account has no more of, which
    /// the client forgets.
    fn inventory_diff(&self, vehicle_tables: InventoryTables, stock_items: &[i64]) -> Value {

        let mut inventory = BTreeMap::new();

        if !vehicle_tables.is_empty() {
            inventory.insert(Value::from(ItemType::Vehicle as i64), tables_value(vehicle_tables));
        }

        for &item in stock_items {

            let Some(descr) = IntCompactDescr::from_int(item) else { continue };
            let count = self.state.item_count(item);

            let table = inventory.entry(Value::from(descr.item_type as i64)).or_insert_with(|| Value::Dict(BTreeMap::new()));
            if let Value::Dict(table) = table {
                table.insert(Value::from(item), if count > 0 { Value::from(count) } else { Value::None });
            }

        }

        Value::Dict(inventory)

    }

    /// The item of this integer descriptor, if the stock may hold it: of one of the stock's
    /// item types.
    fn stock_descr(item: i64) -> Result<IntCompactDescr, Refusal> {
        IntCompactDescr::from_int(item)
            .filter(|descr| STOCK_ITEM_TYPES.contains(&descr.item_type))
            .ok_or(Refusal::WrongArgs("not an item of the stock"))
    }

    /// Whether the client's shop is the current one, else it must load it again.
    fn check_shop_revision(shop_revision: i64) -> Result<(), Refusal> {
        if shop_revision == shop::REVISION { Ok(()) } else { Err(Refusal::ShopDesync) }
    }

    /// The data of a full sync, bringing the client to the given revision.
    pub fn data(&self, revision: i64) -> io::Result<Value> {
        Ok(wgtk::pickle!({
            "rev": revision,
            "inventory": (self.inventory()),
            "stats": (self.stats()),
            "economics": (self.economics()),
            "potapovQuests": (potapov_quests()),
            "cache": (cache(self.state.currencies_data())),
            ("eventsData", "_r"): (self.events.data()?),
            "intUserSettings": (self.state.user_settings_data()),
            "tokens": (self.tokens_data()),
            "holidayOps": (holiday_ops::account_data(&self.state, &self.toy_catalog)),
        }))
    }

    /// The items the account has, by item type: the vehicles' tables of their state by
    /// inventory id, the tankmen's likewise, the crew skins' tables, and the other
    /// items' counts by integer descriptor, of which only the stock's have any.
    fn inventory(&self) -> Value {

        let mut vehicles = InventoryTables::new();
        let mut tankmen = InventoryTables::new();
        // The client reads these tables of every vehicle, which have no entry when empty.
        for table in ["customRoleSlots", "customizationExpiryTime", "enhancements", "igrCustomizationLayout",
            "layoutIndexes", "postProgression", "rent", "repair"] {
            vehicles.insert(table, BTreeMap::new());
        }

        Self::insert_vehicle_tables(self.vehicles(), &mut vehicles, &mut tankmen);
        vehicles.insert("postProgression", self.post_progression_table());

        let mut inventory = BTreeMap::from([
            (Value::from(ItemType::Vehicle as i64), tables_value(vehicles)),
            (Value::from(ItemType::Tankman as i64), tables_value(tankmen)),
            // `SkinInvData`: the skins by id, and those worn by tankman, which the
            // client reads without a default.
            (Value::from(ItemType::CrewSkin as i64), wgtk::pickle!({1: {}, 2: {}})),
            (Value::from("enhancements"), wgtk::pickle!({})),
            (Value::from("telecomOrders"), wgtk::pickle!({})),
        ]);
        let item_types = [
            ItemType::Chassis,
            ItemType::Turret,
            ItemType::Gun,
            ItemType::Engine,
            ItemType::FuelTank,
            ItemType::Radio,
            ItemType::Tankman,
            ItemType::OptionalDevice,
            ItemType::Shell,
            ItemType::Equipment,
            ItemType::CrewSkin,
            ItemType::CrewBook,
        ];
        for item_type in STOCK_ITEM_TYPES {
            inventory.insert(Value::from(item_type as i64), self.stock_table(item_type));
        }
        inventory.insert(Value::from(ItemType::Customization as i64), self.customization_table());
        for item_type in item_types {
            inventory.entry(Value::from(item_type as i64)).or_insert_with(|| wgtk::pickle!({}));
        }
        Value::Dict(inventory)

    }

    /// The inventory table of the stock's items of a type: how many of each, by integer
    /// descriptor.
    fn stock_table(&self, item_type: ItemType) -> Value {
        Value::Dict(self.state.item_stock()
            .filter(|&(item, _)| IntCompactDescr::from_int(item).is_some_and(|descr| descr.item_type == item_type))
            .map(|(item, count)| (Value::from(item), Value::from(count)))
            .collect())
    }

    /// Add the inventory tables of these vehicles, with their inventory ids and their
    /// crews', and of their crews.
    fn insert_vehicle_tables<'a>(
        vehicles: impl Iterator<Item = (i64, Vec<i64>, &'a GarageVehicle)>,
        vehicle_tables: &mut InventoryTables,
        tankman_tables: &mut InventoryTables,
    ) {

        for (id, crew, vehicle) in vehicles {

            let crew_ids = Value::List(crew.iter().copied().map(Value::from).collect());

            let tables = [
                ("crew", crew_ids.clone()),
                ("lastCrew", crew_ids),
                ("extraSettings", Value::from(0)),
            ];

            for (table, value) in tables.into_iter().chain(vehicle.setup_tables()) {
                vehicle_tables.entry(table).or_default().insert(Value::from(id), value);
            }

            for (&tankman_id, tankman) in crew.iter().zip(&vehicle.crew_descrs) {
                tankman_tables.entry("compDescr").or_default().insert(Value::from(tankman_id), Value::Bytes(tankman.encode()));
                tankman_tables.entry("vehicle").or_default().insert(Value::from(tankman_id), Value::from(id));
            }

        }

    }

    /// Each vehicle with its inventory id and its crew's.
    fn vehicles(&self) -> impl Iterator<Item = (i64, Vec<i64>, &GarageVehicle)> {
        let mut next_tankman_id = 1;
        self.vehicles.iter().zip(1..).map(move |(vehicle, id)| {
            let crew = (next_tankman_id..).take(vehicle.crew_descrs.len()).collect();
            next_tankman_id += vehicle.crew_descrs.len() as i64;
            (id, crew, vehicle)
        })
    }

    /// What every account starts with unlocked, which the client keeps as its initial
    /// unlocks.
    fn economics(&self) -> Value {
        wgtk::pickle!({
            "unlocks": (Value::Set(self.tech_tree.initial_unlocks().map(|descr| Value::from(descr.to_int())).collect())),
        })
    }

    /// The account's money and its research (the vehicles and their modules), as its
    /// state keeps them, and its limits.
    fn stats(&self) -> Value {
        wgtk::pickle!({
            "credits": (self.state.credits()),
            "gold": (self.state.gold()),
            "crystal": 0,
            "freeXP": (self.state.free_xp()),
            "equipCoin": 0,
            "eventCoin": 0,
            "bpcoin": 0,
            "slots": SLOTS,
            "berths": BERTHS,
            "unlocks": (Value::Set(self.unlocks().into_iter().map(Value::from).collect())),
            "eliteVehicles": (Value::Set(self.elite_vehicles())),
            "multipliedXPVehs": (Value::Set(BTreeSet::new())),
            "multipliedRankedBattlesVehs": (Value::Set(BTreeSet::new())),
            "vehTypeXP": (self.state.vehicle_xp_data()),
            "vehTypeLocks": {},
            "globalVehicleLocks": {},
            "maxResearchedLevelByNation": {},
            "prestigeMilestonesAchieved": {},
            "weeklyVehicleCrystals": {},
            "restrictions": {},
            "dossier": (Value::Bytes(Vec::new())),
            "clanInfo": None,
            "language": "en",
            "XPpp": 0.0,
            "accOnline": 0,
            "accOffline": 0,
            "applyAdditionalXPCount": 0,
            "applyAdditionalWoTPlusXPCount": 0,
            "dailyPlayHours": [0],
            "playLimits": ((172800, ""), (1209600, "")),
            "dummySessionStats": {
                "base": {"credits": 0, "xp": 0},
                "premium": {"credits": 0, "xp": 0},
                "totalDailyAppliedAdditionalXP": 0,
            },
            "denunciationsLeft": 10,
            "finPswdAttemptsLeft": 5,
            "hasFinPassword": false,
            "freeTMenLeft": 0,
            "freeVehiclesLeft": 0,
            "vehicleSellsLeft": 5,
            "fortResource": 0,
            "tkillIsSuspected": false,
        })
    }

}

impl GarageVehicle {

    /// A vehicle as it is bought, of this definition, whose crew's passports are of
    /// those of its nation `passports` has loaded or loads.
    fn new(fs: &ResFilesystem, passports: &mut HashMap<u8, Passports>, def: &VehicleDef) -> io::Result<Self> {

        let nation = def.descr.nation;
        if !passports.contains_key(&nation) {
            passports.insert(nation, Passports::load(fs, nation)?);
        }
        let passports = &passports[&nation];

        let crew_descrs = def.crew_roles.iter().enumerate().map(|(i, &role)| TankmanDescr {
            nation,
            flags: vec![0],
            vehicle_type_id: def.descr.type_id,
            role,
            skills_efficiency_xp: 100_000,
            skills: Vec::new(),
            last_skill_level: 0,
            free_skills: 0,
            bonus_skills: Vec::new(),
            first_name_id: passports.first_names[i % passports.first_names.len()],
            last_name_id: passports.last_names[i % passports.last_names.len()],
            icon_id: passports.icons[i % passports.icons.len()],
            free_xp: 0,
            dossier: Vec::new(),
        }).collect();

        let shells = def.default_ammo().into_iter()
            .flat_map(|(cd, count)| [cd.to_int(), i64::from(count)])
            .collect();

        Ok(Self {
            name: def.name.clone(),
            descr: def.descr.clone(),
            class: def.class,
            crew_descrs,
            setups: VehicleSetups::new(shells),
            shell_descrs: def.shells.iter().map(|&(cd, _)| cd).collect(),
            max_ammo: def.max_ammo,
            slots: def.slots.clone(),
            has_post_progression_tree: def.post_progression_tree.is_some(),
        })

    }

    /// Its nation and name, `germany:G42_Maus` say, as the configuration names it.
    pub fn qualified_name(&self) -> String {
        let nation = NATIONS.get(usize::from(self.descr.nation)).copied().unwrap_or_default();
        format!("{nation}:{}", self.name)
    }

    /// The vehicle's setups, as the battle gives them to its vehicle: its loadouts of
    /// shells, consumables, optional devices and battle boosters, one list per setup, `0`
    /// for an empty slot.
    pub fn setups(&self) -> Value {
        wgtk::pickle!({
            "boostersSetups": (Self::lists_value(self.setups.boosters_layouts())),
            "devicesSetups": (Self::lists_value(self.setups.devices_layouts())),
            "eqsSetups": (Self::lists_value(self.setups.eqs_layouts())),
            "shellsSetups": (Self::lists_value(self.setups.shells_layouts())),
        })
    }

    /// The setup each group of its setups is on, by group id: the inventory's
    /// `layoutIndexes` and the battle's `setupsIndexes`. Each group has its entry, which
    /// the client's prebattle setups read by group.
    pub fn setups_indexes(&self) -> Value {
        Value::Dict(self.setups.layout_indexes()
            .map(|(group, setup)| (Value::from(group.wire()), Value::from(setup as i64)))
            .collect())
    }

    /// The shells it carries in the order of its gun's shells, how many of each, none
    /// of those its layout doesn't list.
    pub fn battle_ammo(&self) -> Vec<(i64, u32)> {
        self.layout_ammo(self.setups.shells())
    }

    /// The shells of each setup of its group of equipment and shells, as
    /// [`Self::battle_ammo`] lists those it carries: what a battle switches between.
    pub fn battle_setup_ammo(&self) -> Vec<Vec<(i64, u32)>> {
        self.setups.shells_layouts().iter().map(|layout| self.layout_ammo(layout)).collect()
    }

    /// The consumables it carries into a battle, by integer descriptor, in the order of its
    /// slots, none of the empty ones.
    pub fn battle_consumables(&self) -> Vec<i64> {
        Self::fitted(self.setups.eqs())
    }

    /// The consumables of each setup of its group of equipment and shells, as
    /// [`Self::battle_consumables`] lists those it carries.
    pub fn battle_setup_consumables(&self) -> Vec<Vec<i64>> {
        self.setups.eqs_layouts().iter().map(|layout| Self::fitted(layout)).collect()
    }

    /// The shells of this layout, `[shell, count, ...]`, in the order of its gun's shells,
    /// how many of each, none of those the layout doesn't list.
    fn layout_ammo(&self, layout: &[i64]) -> Vec<(i64, u32)> {
        self.shell_descrs.iter()
            .map(|descr| {
                let count = VehicleSetups::layout_shell_counts(layout)
                    .filter(|&(shell, _)| shell == descr.to_int())
                    .map(|(_, count)| count)
                    .sum::<i64>();
                (descr.to_int(), count.max(0) as u32)
            })
            .collect()
    }

    /// The items of this layout, none of the empty slots.
    fn fitted(layout: &[i64]) -> Vec<i64> {
        layout.iter().copied().filter(|&item| item != 0).collect()
    }

    /// Its compact descriptor: its modules and the optional devices it wears, which the
    /// client reads its characteristics from.
    pub fn compact_descr(&self) -> Vec<u8> {

        let mut descr = self.descr.clone();
        descr.optional_devices = self.worn_devices();

        descr.encode()

    }

    /// The optional devices of its compact descriptor, which lists its slots from the last
    /// (`VehicleDescr.makeCompactDescr`, from decompiled source, `common/items/vehicles.py:1012-1056`
    /// and `:1396-1405`): the device of slot `slot` is at `slot count - 1 - slot`.
    fn worn_devices(&self) -> Vec<Option<u16>> {

        let devices = self.setups.devices();
        let slot_count = self.slots.device_slots();

        (0..slot_count)
            .map(|index| devices.get(slot_count - 1 - index).copied().filter(|&item| item != 0))
            .map(|item| item.and_then(IntCompactDescr::from_int).map(|descr| descr.id))
            .collect()

    }

    /// Its inventory tables of the loadout and settings that change with what it carries,
    /// by table name: its shells, their layouts for its turret and gun, its consumables,
    /// battle boosters and optional devices with their layouts, its compact descriptor
    /// that carries the devices, and its settings.
    fn setup_tables(&self) -> Vec<(&'static str, Value)> {

        let layout_key = wgtk::pickle!(((self.descr.turret_int_descr().to_int()), (self.descr.gun_int_descr().to_int())));

        vec![
            ("shells", Self::ints_value(&self.setups.installed_shells())),
            ("shellsLayout", Value::Dict(BTreeMap::from([(layout_key, Self::lists_value(self.setups.shells_layouts()))]))),
            ("settings", Value::from(self.setups.settings())),
            ("layoutIndexes", self.setups_indexes()),
            ("compDescr", Value::Bytes(self.compact_descr())),
            ("eqs", Self::ints_value(&VehicleSetups::installed_equipment(self.setups.eqs_layouts()))),
            ("eqsLayout", Self::lists_value(self.setups.eqs_layouts())),
            ("boosters", Self::ints_value(&VehicleSetups::installed_equipment(self.setups.boosters_layouts()))),
            ("boostersLayout", Self::lists_value(self.setups.boosters_layouts())),
            ("devicesLayout", Self::lists_value(self.setups.devices_layouts())),
        ]

    }

    /// A list of integers as the account lists them.
    fn ints_value(ints: &[i64]) -> Value {
        Value::List(ints.iter().copied().map(Value::from).collect())
    }

    /// A list of lists of integers as the account lists them, one layout per setup.
    fn lists_value(lists: &[Vec<i64>]) -> Value {
        Value::List(lists.iter().map(|ints| Self::ints_value(ints)).collect())
    }

}

/// Inventory tables as the client has them: each table's entries by inventory id, by name.
fn tables_value(tables: InventoryTables) -> Value {
    Value::dict(tables.into_iter().map(|(name, table)| (name, Value::Dict(table))))
}

/// A table of the customization items by their type, then their id, then a key, as the client's
/// customization inventory has them: each entry is an item's integer descriptor, the key,
/// and the value there.
fn nested_table(entries: impl Iterator<Item = (i64, i64, Value)>) -> Value {

    let mut types = BTreeMap::<Value, BTreeMap<Value, BTreeMap<Value, Value>>>::new();

    for entry in entries {

        let Some(descr) = IntCompactDescr::from_int(entry.0) else { continue };

        types.entry(Value::from(i64::from(descr.nation))).or_default()
            .entry(Value::from(i64::from(descr.id))).or_default()
            .insert(Value::from(entry.1), entry.2);

    }

    Value::Dict(types.into_iter()
        .map(|(kind, ids)| {
            let ids = ids.into_iter().map(|(id, keys)| (id, Value::Dict(keys))).collect();
            (kind, Value::Dict(ids))
        })
        .collect())

}

/// The personal missions of an account that has none.
fn potapov_quests() -> Value {
    let campaign = || wgtk::pickle!({
        "lastIDs": {},
        "rewards": ({}, {}),
        "selected": (Value::Set(BTreeSet::new())),
        "slots": 3,
    });
    wgtk::pickle!({
        "activeCampaigns": [],
        // The progress of no quest.
        "compDescr": (Value::Bytes(Vec::new())),
        "lastActiveOperationID": None,
        "regular": (campaign()),
        "pm2": (campaign()),
        "pm3": (campaign()),
        "pm4": (campaign()),
        "tiles": (Value::Set(BTreeSet::new())),
    })
}

/// What the client caches of the account's state on the server, notably that it may
/// spend its money.
fn cache(dynamic_currencies: Value) -> Value {
    wgtk::pickle!({
        "isResourcesConsumptionAllowed": true,
        "isEmergencyModeEnabled": false,
        "isFinPswdVerified": false,
        "isSsrPlayEnabled": false,
        "SPA": {},
        "activeOrders": {},
        "clanFortState": 0,
        "clanMembers": {},
        "comp7": {"isOnline": false, "qualification": {"battles": [], "state": "in_progress"}},
        "dynamicCurrencies": (dynamic_currencies),
        "entitlements": {},
        "gameRestrictions": {"payment": {}, "privateChat": {}, "publicChat": {}, "session": {}, "settings": {}},
        "giftsData": {"isReady": false},
        "potapovQuestIDs": {},
        "vehsLock": {},
    })
}

/// The ids of the names and portraits a nation's tankmen are given: those of its first
/// normal group of men, which the client checks theirs against.
#[derive(Debug)]
struct Passports {
    first_names: Vec<u16>,
    last_names: Vec<u16>,
    icons: Vec<u16>,
}

impl Passports {

    fn load(fs: &ResFilesystem, nation: u8) -> io::Result<Self> {
        let nation_name = NATIONS.get(nation as usize)
            .ok_or_else(|| item_defs::invalid(format!("no nation {nation}")))?;
        let config = item_defs::read_xml(fs, &format!("scripts/item_defs/tankmen/{nation_name}.xml"))?;
        let group = config.get_child_element("normalGroups").into_iter()
            .flat_map(Element::iter_child_elements)
            .map(|(_, group)| group)
            .find(|group| group.get_child_string("sex").map(str::trim) == Some("male")
                && group.get_child_boolean("notInShop") != Some(true))
            .ok_or_else(|| item_defs::invalid(format!("no group of men among the {nation_name} tankmen")))?;
        // Ids are named `_<id>`.
        let ids = |name: &str| -> io::Result<Vec<u16>> {
            let ids = group.get_child_element(name).into_iter()
                .flat_map(Element::iter_children_all)
                .filter_map(|(key, _)| key.strip_prefix('_')?.parse().ok())
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Err(item_defs::invalid(format!("no {name} for the {nation_name} tankmen")));
            }
            Ok(ids)
        };
        Ok(Self {
            first_names: ids("firstNames")?,
            last_names: ids("lastNames")?,
            icons: ids("icons")?,
        })
    }

}

/// A value as streamed: pickled, then zlib-compressed.
pub fn compress(value: &Value) -> io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    pickle::to_writer(&mut encoder, value)?;
    encoder.finish()
}

/// The description of a resource stream: the pickled `(len, crc32)` the client checks
/// the data against (`game.onStreamComplete`), the CRC signed as Python 2's
/// `zlib.crc32` gives it.
pub fn resource_description(data: &[u8]) -> Vec<u8> {
    let crc32 = crc32fast::hash(data) as i32;
    let description = Value::Tuple(vec![Value::I64(data.len() as i64), Value::I64(crc32.into())]);
    pickle::to_bytes(&description)
}


#[cfg(test)]
mod tests {

    use std::fs;

    use crate::game::outfit_component_kind::OutfitComponentKind;
    use crate::game::customization_type::CustomizationType;
    use crate::game::outfit_component::OutfitComponent;
    use crate::game::artefact_def::ArtefactDef;

    use super::*;

    /// With the game's `res` directory in `WGT_RES_PATH`: an account starts with the
    /// first vehicle of every tree, researches the first vehicle of one, in the order its
    /// requirements allow, spending free experience, buys the next vehicle and finds it
    /// again in a later session, from its state file.
    #[test]
    fn real_research_and_purchase() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let tech_tree = Arc::new(TechTree::load(&fs).unwrap());
        let prices = ItemPrices::load(&fs).unwrap();

        let path = std::env::temp_dir().join(format!("wot-garage-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);

        let state = AccountState::load(Some(&path)).unwrap();
        let mut garage = Garage::new(&fs, &[], Events::default(), state, Arc::clone(&tech_tree), &prices).unwrap();

        // The first vehicles of the trees are unlocked, but not owned.
        let unlocks = garage.unlocks();
        assert!(tech_tree.roots().iter().all(|root| unlocks.contains(&root.to_int())));
        assert!(garage.vehicles.is_empty());

        // Its next vehicle, which its modules' research unlocks.
        let root = tech_tree.roots().iter()
            .copied()
            .find(|root| tech_tree.vehicle(*root).is_some_and(|vehicle| {
                (0..).map_while(|index| vehicle.unlock_def(index)).any(|unlock| unlock.item().item_type == ItemType::Vehicle)
            }))
            .expect("a root with a next vehicle");
        let unlock_defs = (0..).map_while(|index| tech_tree.vehicle(root).unwrap().unlock_def(index)).collect::<Vec<_>>();
        let next_index = unlock_defs.iter()
            .position(|unlock| unlock.item().item_type == ItemType::Vehicle)
            .unwrap();
        let next = unlock_defs[next_index].item();

        // It can't be bought before it is researched, nor researched before its modules.
        assert!(garage.buy_vehicle(&fs, next.to_int()).unwrap().is_err());
        let needs_modules = unlock_defs[next_index].required().iter().any(|required| !garage.unlocks().contains(&required.to_int()));
        assert_eq!(garage.research(root.to_int(), next_index as i64).unwrap().is_err(), needs_modules);

        // Wrong requests are refused rather than failing.
        assert_eq!(garage.research(root.to_int(), -1).unwrap().unwrap_err(), Refusal::WrongArgs("no such research"));
        assert_eq!(garage.research(ItemType::Chassis as i64, 0).unwrap().unwrap_err(), Refusal::WrongArgs("not a vehicle"));

        let free_xp = garage.state.free_xp();
        for _ in 0..8 {
            for index in 0..unlock_defs.len() {
                let _ = garage.research(root.to_int(), index as i64).unwrap();
            }
        }

        assert!(garage.unlocks().contains(&next.to_int()), "the next vehicle was not researched");
        assert!(garage.state.free_xp() < free_xp);
        assert!(unlock_defs.iter().all(|unlock| garage.unlocks().contains(&unlock.item().to_int())));
        assert_eq!(garage.research(root.to_int(), next_index as i64).unwrap().unwrap_err(), Refusal::Failure("the item is already unlocked"));

        // It buys it once, for its price.
        let credits = garage.state.credits();
        let diff = garage.buy_vehicle(&fs, next.to_int()).unwrap().expect("a purchase");
        assert!(diff.iter().any(|(section, _)| *section == "inventory"));
        assert_eq!(garage.vehicles.len(), 1);
        assert!(garage.state.credits() < credits);
        assert!(garage.buy_vehicle(&fs, next.to_int()).unwrap().is_err());

        // A later session finds it all again.
        let state = AccountState::load(Some(&path)).unwrap();
        let later = Garage::new(&fs, &[], Events::default(), state, tech_tree, &prices).unwrap();
        assert_eq!(later.vehicles.len(), 1);
        assert_eq!(later.vehicles[0].descr.int_descr(), next);
        assert_eq!(later.unlocks(), garage.unlocks());
        assert_eq!(later.state.free_xp(), garage.state.free_xp());
        assert_eq!(later.state.credits(), garage.state.credits());

        fs::remove_file(&path).unwrap();

    }

    /// The section of a diff of this name.
    fn section<'a>(diff: &'a [(&'static str, Value)], name: &str) -> &'a Value {
        diff.iter().find(|(section, _)| *section == name).map(|(_, value)| value).expect("a section")
    }

    /// The entry of a dict.
    fn entry<'a>(dict: &'a Value, key: impl Into<Value>) -> &'a Value {
        match dict {
            Value::Dict(entries) => entries.get(&key.into()).expect("an entry"),
            other => panic!("not a dict: {other:?}"),
        }
    }

    /// A list of integers.
    fn ints(values: &[i64]) -> Value {
        Value::List(values.iter().copied().map(Value::from).collect())
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: a vehicle's shells are kept, and
    /// the account buys and sells items of its stock, fills the vehicle from it and with
    /// what it buys, changes the vehicle's settings, and finds all that in a later session.
    #[test]
    fn real_stock_and_shells() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let tech_tree = Arc::new(TechTree::load(&fs).unwrap());
        let prices = ItemPrices::load(&fs).unwrap();
        let def = VehicleDef::load(&fs, "ussr", "R12_A-20").unwrap();

        let path = std::env::temp_dir().join(format!("wot-garage-shells-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);

        let state = AccountState::load(Some(&path)).unwrap();
        let mut garage = Garage::new(&fs, std::slice::from_ref(&def), Events::default(), state, Arc::clone(&tech_tree), &prices).unwrap();

        // A new vehicle carries its default shells, and tells so in the inventory.
        let default_shells = garage.vehicles[0].setups.shells().to_vec();
        assert_eq!(default_shells.len(), 2 * def.shells.len());
        assert_eq!(garage.vehicles[0].setups.settings(), 14);
        let inventory = garage.inventory();
        assert_eq!(entry(entry(entry(&inventory, ItemType::Vehicle as i64), "shells"), 1), &ints(&default_shells));
        assert_eq!(entry(&inventory, ItemType::Shell as i64), &Value::Dict(BTreeMap::new()));

        let shell = garage.vehicles[0].shell_descrs[0];
        let price = garage.item_prices[&shell];
        assert_eq!((price.currency, price.amount > 0), ("credits", true));

        // Buying charges the shop's price, and keeps the shells in the stock.
        let credits = garage.state.credits();
        let request = BuyItemRequest::from_args(shop::REVISION, shell.to_int(), 10, 0).unwrap();
        let diff = garage.buy_item(&request).unwrap().expect("a purchase");
        assert_eq!(garage.state.credits(), credits - 10 * price.amount);
        assert_eq!(garage.state.item_count(shell.to_int()), 10);
        assert_eq!(entry(entry(section(&diff, "inventory"), ItemType::Shell as i64), shell.to_int()), &Value::from(10));
        assert_eq!(entry(section(&diff, "stats"), "credits"), &Value::from(credits - 10 * price.amount));

        // A stale shop, an item the stock doesn't hold or the shop doesn't sell, and too
        // little money, are refused and change nothing.
        let credits = garage.state.credits();
        let stale = BuyItemRequest::from_args(shop::REVISION + 1, shell.to_int(), 1, 0).unwrap();
        assert_eq!(garage.buy_item(&stale).unwrap().unwrap_err(), Refusal::ShopDesync);
        let vehicle_item = BuyItemRequest::from_args(shop::REVISION, def.descr.int_descr().to_int(), 1, 0).unwrap();
        assert_eq!(garage.buy_item(&vehicle_item).unwrap().unwrap_err(), Refusal::WrongArgs("not an item of the stock"));
        let unknown = IntCompactDescr { item_type: ItemType::Shell, nation: 0, id: 60_000 };
        let unknown_item = BuyItemRequest::from_args(shop::REVISION, unknown.to_int(), 1, 0).unwrap();
        assert_eq!(garage.buy_item(&unknown_item).unwrap().unwrap_err(), Refusal::WrongArgs("the shop does not sell the item"));
        let too_many = BuyItemRequest::from_args(shop::REVISION, shell.to_int(), MAX_ITEM_COUNT + 1, 0).unwrap();
        assert_eq!(garage.buy_item(&too_many).unwrap().unwrap_err(), Refusal::WrongArgs("the count is out of range"));
        garage.state.change_stock(-(credits - 1), 0, &[]).unwrap().unwrap();
        let broke = BuyItemRequest::from_args(shop::REVISION, shell.to_int(), 2, 0).unwrap();
        assert_eq!(garage.buy_item(&broke).unwrap().unwrap_err(), Refusal::Failure("not enough money"));
        garage.state.change_stock(credits - 1, 0, &[]).unwrap().unwrap();
        assert_eq!(garage.state.credits(), credits);
        assert_eq!(garage.state.item_count(shell.to_int()), 10);

        // Gold equipment costs gold, or credits at the exchange rate when the client says
        // so. The game's shells are all priced in credits.
        let gold_item = garage.item_prices.iter()
            .find(|(descr, price)| descr.item_type == ItemType::Equipment && price.currency == "gold")
            .map(|(descr, price)| (*descr, *price))
            .expect("gold equipment");
        if garage.items_not_in_shop.contains(&gold_item.0) {
            let not_sold = BuyItemRequest::from_args(shop::REVISION, gold_item.0.to_int(), 1, 0).unwrap();
            assert_eq!(garage.buy_item(&not_sold).unwrap().unwrap_err(), Refusal::WrongArgs("the shop does not sell the item"));
            // The game's data has no gold item on sale, so this one is put on sale.
            garage.items_not_in_shop.remove(&gold_item.0);
        }
        let gold = garage.state.gold();
        let credits = garage.state.credits();
        let with_gold = BuyItemRequest::from_args(shop::REVISION, gold_item.0.to_int(), 2, 0).unwrap();
        garage.buy_item(&with_gold).unwrap().expect("a purchase with gold");
        assert_eq!((garage.state.gold(), garage.state.credits()), (gold - 2 * gold_item.1.amount, credits));
        let with_credits = BuyItemRequest::from_args(shop::REVISION, gold_item.0.to_int(), 3, 1).unwrap();
        garage.buy_item(&with_credits).unwrap().expect("a purchase with credits");
        assert_eq!(garage.state.gold(), gold - 2 * gold_item.1.amount);
        assert_eq!(garage.state.credits(), credits - 3 * gold_item.1.amount * shop::EXCHANGE_RATE_FOR_SHELLS_AND_EQS);
        assert_eq!(garage.state.item_count(gold_item.0.to_int()), 5);

        // An item priced in gold sells for credits, the exchange rate applied.
        let credits = garage.state.credits();
        let sale = SellItemRequest::from_args(shop::REVISION, ItemType::Equipment as i64, gold_item.0.to_int(), 5).unwrap();
        garage.sell_item(&sale).unwrap().expect("a sale");
        let gold_sale_price = (gold_item.1.amount as f64 * shop::EXCHANGE_RATE_FOR_SHELLS_AND_EQS as f64 * shop::SELL_PRICE_FACTOR).ceil() as i64;
        assert_eq!(garage.state.credits(), credits + 5 * gold_sale_price);
        assert_eq!(garage.state.item_count(gold_item.0.to_int()), 0);

        // The stock is not only shells: an optional device is kept and sent the same way.
        let device = garage.item_prices.iter()
            .find(|(descr, price)| descr.item_type == ItemType::OptionalDevice && price.currency == "credits" && !garage.items_not_in_shop.contains(descr))
            .map(|(descr, _)| *descr)
            .expect("an optional device in the shop");
        let diff = garage.buy_item(&BuyItemRequest::from_args(shop::REVISION, device.to_int(), 1, 0).unwrap()).unwrap().expect("a purchase");
        assert_eq!(entry(entry(section(&diff, "inventory"), ItemType::OptionalDevice as i64), device.to_int()), &Value::from(1));
        let inventory = garage.inventory();
        assert_eq!(entry(entry(&inventory, ItemType::OptionalDevice as i64), device.to_int()), &Value::from(1));
        garage.state.remove_item(device.to_int(), 1).unwrap().unwrap();

        // Selling brings the shop's sell price, rounded up for each item, and only of what
        // the stock holds, of the type the client says.
        let credits = garage.state.credits();
        let sale = SellItemRequest::from_args(shop::REVISION, ItemType::Shell as i64, shell.to_int(), 4).unwrap();
        let diff = garage.sell_item(&sale).unwrap().expect("a sale");
        let sale_price = (price.amount as f64 * shop::SELL_PRICE_FACTOR).ceil() as i64;
        assert_eq!(garage.state.credits(), credits + 4 * sale_price);
        assert_eq!(garage.state.item_count(shell.to_int()), 6);
        assert_eq!(entry(entry(section(&diff, "inventory"), ItemType::Shell as i64), shell.to_int()), &Value::from(6));
        let too_much = SellItemRequest::from_args(shop::REVISION, ItemType::Shell as i64, shell.to_int(), 7).unwrap();
        assert_eq!(garage.sell_item(&too_much).unwrap().unwrap_err(), Refusal::Failure("not enough items"));
        let wrong_type = SellItemRequest::from_args(shop::REVISION, ItemType::Equipment as i64, shell.to_int(), 1).unwrap();
        assert_eq!(garage.sell_item(&wrong_type).unwrap().unwrap_err(), Refusal::WrongArgs("the item is not of that type"));
        let stale = SellItemRequest::from_args(0, ItemType::Shell as i64, shell.to_int(), 1).unwrap();
        assert_eq!(garage.sell_item(&stale).unwrap().unwrap_err(), Refusal::ShopDesync);
        assert_eq!(garage.state.item_count(shell.to_int()), 6);

        // Filling the vehicle with the first shell only takes the stock first, buys what it
        // still lacks, and gives the other shells it unloads to the stock.
        let vehicle = &garage.vehicles[0];
        let max_ammo = i64::from(vehicle.max_ammo);
        let carried = vehicle.setups.shell_count(shell.to_int());
        let others = vehicle.shell_descrs[1..].iter()
            .map(|descr| (descr.to_int(), vehicle.setups.shell_count(descr.to_int())))
            .collect::<Vec<_>>();
        let mut layout = vec![shop::REVISION as i32, 1, 2 * vehicle.shell_descrs.len() as i32];
        for (index, descr) in vehicle.shell_descrs.iter().enumerate() {
            layout.extend([descr.to_int() as i32, if index == 0 { max_ammo as i32 } else { 0 }]);
        }
        layout.extend([0, 0]);

        let credits = garage.state.credits();
        let in_stock = garage.state.item_count(shell.to_int());
        let from_stock = (max_ammo - carried).min(in_stock);
        let to_buy = max_ammo - carried - from_stock;
        let request = LayoutRequest::from_set_and_fill_args(&layout).unwrap();
        let diff = garage.fill_layouts(&request).unwrap().expect("a filled vehicle");

        let mut full = vec![shell.to_int(), max_ammo];
        full.extend(others.iter().flat_map(|&(descr, _)| [descr, 0]));
        assert_eq!(garage.vehicles[0].setups.shells(), full);
        assert_eq!(garage.state.credits(), credits - to_buy * price.amount);
        assert_eq!(garage.state.item_count(shell.to_int()), in_stock - from_stock);
        for &(descr, count) in &others {
            assert_eq!(garage.state.item_count(descr), count);
        }
        let vehicle_tables = entry(section(&diff, "inventory"), ItemType::Vehicle as i64);
        assert_eq!(entry(entry(vehicle_tables, "shells"), 1), &ints(&full));
        let layout_key = wgtk::pickle!(((def.descr.turret_int_descr().to_int()), (def.descr.gun_int_descr().to_int())));
        assert_eq!(entry(entry(entry(vehicle_tables, "shellsLayout"), 1), layout_key), &Value::List(vec![ints(&full)]));
        assert_eq!(entry(section(&diff, "stats"), "credits"), &Value::from(credits - to_buy * price.amount));

        // The battle loads them in the order of the gun's shells.
        let ammo = garage.vehicles[0].battle_ammo();
        assert_eq!(ammo.iter().map(|&(descr, _)| descr).collect::<Vec<_>>(), def.shot_defs.iter().map(|shot| shot.compact_descr.to_int()).collect::<Vec<_>>());
        assert_eq!(ammo[0], (shell.to_int(), max_ammo as u32));
        assert!(ammo[1..].iter().all(|&(_, count)| count == 0));

        // The requests the garage can't grant change nothing.
        let credits = garage.state.credits();
        let over = [shop::REVISION as i32, 1, 2, shell.to_int() as i32, max_ammo as i32 + 1, 0, 0];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&over).unwrap()).unwrap().unwrap_err(), Refusal::Failure("more shells than the gun holds"));
        let foreign = IntCompactDescr { id: shell.id + 1000, ..shell };
        let foreign = [shop::REVISION as i32, 1, 2, foreign.to_int() as i32, 1, 0, 0];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&foreign).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("the gun does not fire the shell"));
        let no_vehicle = [shop::REVISION as i32, 99, 2, shell.to_int() as i32, 1, 0, 0];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&no_vehicle).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("no such vehicle"));
        let with_equipment = [shop::REVISION as i32, 1, 2, shell.to_int() as i32, 1, 1, 1, 5];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&with_equipment).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("an equipment has no count"));
        let stale = [shop::REVISION as i32 + 1, 1, 2, shell.to_int() as i32, 1, 0, 0];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&stale).unwrap()).unwrap().unwrap_err(), Refusal::ShopDesync);
        assert_eq!(garage.vehicles[0].setups.shells(), full);
        assert_eq!(garage.state.credits(), credits);

        // A request of no shells, and none of equipment, leaves the vehicle as it is.
        let nothing = [shop::REVISION as i32, 1, 0, 0, 0];
        garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&nothing).unwrap()).unwrap().expect("nothing to change");
        assert_eq!(garage.vehicles[0].setups.shells(), full);

        // Equipping draws on the stock only: it can't make up what the stock lacks.
        let second = garage.vehicles[0].shell_descrs[1].to_int();
        garage.buy_item(&BuyItemRequest::from_args(shop::REVISION, second, 5, 0).unwrap()).unwrap().expect("a purchase");
        let in_stock = garage.state.item_count(second);
        let first_in_stock = garage.state.item_count(shell.to_int());
        assert!(in_stock >= 5);
        let equip = [1, shell.to_int() as i32, max_ammo as i32 - 1, second as i32, 1];
        garage.fill_layouts(&LayoutRequest::from_equip_shells_args(&equip).unwrap()).unwrap().expect("equipped from the stock");
        assert_eq!(garage.state.item_count(second), in_stock - 1);
        assert_eq!(garage.state.item_count(shell.to_int()), first_in_stock + 1);
        let more = [1, shell.to_int() as i32, 0, second as i32, max_ammo as i32];
        let more = LayoutRequest::from_equip_shells_args(&more).unwrap();
        if max_ammo > in_stock {
            assert_eq!(garage.fill_layouts(&more).unwrap().unwrap_err(), Refusal::Failure("not enough shells in the stock"));
        }

        // A setting is turned off and on, and only the known ones.
        let diff = garage.change_vehicle_setting(&VehicleSettingRequest::from_args(1, 4, 0)).unwrap().expect("a setting");
        assert_eq!(garage.vehicles[0].setups.settings(), 10);
        assert_eq!(entry(entry(entry(section(&diff, "inventory"), ItemType::Vehicle as i64), "settings"), 1), &Value::from(10));
        assert_eq!(garage.change_vehicle_setting(&VehicleSettingRequest::from_args(1, 6, 1)).unwrap().unwrap_err(), Refusal::WrongArgs("not a vehicle setting"));
        assert_eq!(garage.change_vehicle_setting(&VehicleSettingRequest::from_args(2, 4, 1)).unwrap().unwrap_err(), Refusal::WrongArgs("no such vehicle"));
        assert_eq!(garage.vehicles[0].setups.settings(), 10);

        // A later session finds the stock, the shells, the settings and the balances.
        let state = AccountState::load(Some(&path)).unwrap();
        let later = Garage::new(&fs, std::slice::from_ref(&def), Events::default(), state, tech_tree, &prices).unwrap();
        assert_eq!(later.vehicles[0].setups, garage.vehicles[0].setups);
        assert_eq!(later.vehicles[0].battle_ammo(), garage.vehicles[0].battle_ammo());
        assert_eq!(later.state.item_stock().collect::<Vec<_>>(), garage.state.item_stock().collect::<Vec<_>>());
        assert_eq!((later.state.credits(), later.state.gold()), (garage.state.credits(), garage.state.gold()));
        assert_eq!(later.inventory(), garage.inventory());
        let inventory = later.inventory();
        assert_eq!(entry(entry(entry(&inventory, ItemType::Vehicle as i64), "settings"), 1), &Value::from(10));
        assert_eq!(entry(entry(&inventory, ItemType::Shell as i64), second), &Value::from(later.state.item_count(second)));

        fs::remove_file(&path).unwrap();

    }

    /// The account of a state file of this name, with the game's `res` directory in
    /// `WGT_RES_PATH`, and a Russian A-20 as its only vehicle: three optional devices, three
    /// consumables and a battle booster. With the loaded game data to rebuild it from.
    fn real_garage(name: &str) -> Option<(Garage, ResFilesystem, std::path::PathBuf)> {

        let res = std::env::var("WGT_RES_PATH").ok()?;
        let fs = ResFilesystem::new(res).unwrap();
        let tech_tree = Arc::new(TechTree::load(&fs).unwrap());
        let prices = ItemPrices::load(&fs).unwrap();
        let def = VehicleDef::load(&fs, "ussr", "R12_A-20").unwrap();

        let path = std::env::temp_dir().join(format!("wot-garage-{name}-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);

        let state = AccountState::load(Some(&path)).unwrap();
        let garage = Garage::new(&fs, std::slice::from_ref(&def), Events::default(), state, tech_tree, &prices).unwrap();

        Some((garage, fs, path))

    }

    /// The same account in a later session.
    fn later_session(garage: &Garage, fs: &ResFilesystem, path: &std::path::Path) -> Garage {

        let def = VehicleDef::load(fs, "ussr", "R12_A-20").unwrap();
        let state = AccountState::load(Some(path)).unwrap();
        let prices = ItemPrices::load(fs).unwrap();

        Garage::new(fs, std::slice::from_ref(&def), Events::default(), state, Arc::clone(&garage.tech_tree), &prices).unwrap()

    }

    /// The optional devices and equipment of the game, in the order of their descriptors.
    fn artefacts_sorted(garage: &Garage) -> Vec<&ArtefactDef> {

        let mut artefacts = garage.fitting.catalog().artefacts().collect::<Vec<_>>();
        artefacts.sort_by_key(|artefact| artefact.descr().to_int());

        artefacts

    }

    /// Whether the shop sells this item, for credits.
    fn sold_for_credits(garage: &Garage, artefact: &ArtefactDef) -> bool {
        garage.item_prices.get(&artefact.descr()).is_some_and(|price| price.currency == "credits" && price.amount > 0)
            && !garage.items_not_in_shop.contains(&artefact.descr())
    }

    /// What this many of an item cost in the shop, in credits and gold.
    fn price_of(garage: &Garage, item: IntCompactDescr, count: i64) -> (i64, i64) {

        let price = garage.item_prices[&item];

        match price.currency {
            "credits" => (price.amount * count, 0),
            "gold" => (0, price.amount * count),
            other => panic!("an item priced in {other}"),
        }

    }

    /// The compact descriptor the vehicle's `compDescr` table of this diff has.
    fn comp_descr(diff: &[(&'static str, Value)]) -> VehicleDescr {

        let table = entry(entry(section(diff, "inventory"), ItemType::Vehicle as i64), "compDescr");

        match entry(table, 1) {
            Value::Bytes(descr) => VehicleDescr::decode(descr).unwrap(),
            other => panic!("not a descriptor: {other:?}"),
        }

    }

    /// The command arguments of an equipment layout.
    fn equip_args(layout: &[i64]) -> Vec<i32> {
        std::iter::once(1).chain(layout.iter().map(|&item| item as i32)).collect()
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: the account buys equipment and a
    /// battle booster, fits them to a vehicle's slots, swaps and takes them off, fills the
    /// vehicle's equipment together with its shells buying what it lacks, buys and fits one
    /// at once, and finds all that in a later session, and in its battle's setups.
    #[test]
    fn real_equipment() {

        let Some((mut garage, fs, path)) = real_garage("equipment") else { return };

        let slots = garage.vehicles[0].slots.clone();
        assert_eq!((slots.device_slots(), slots.equipment_slots(), slots.booster_slots()), (3, 3, 1));

        // Three consumables that go together, and a battle booster, which the shop's data may
        // not sell, so that it is put on sale.
        let consumables = artefacts_sorted(&garage).into_iter()
            .filter(|artefact| artefact.equipment_type() == Some(EquipmentType::Regular))
            .filter(|artefact| artefact.descr().item_type == ItemType::Equipment)
            .filter(|artefact| sold_for_credits(&garage, artefact) && artefact.fits_vehicle(&slots))
            .map(ArtefactDef::descr)
            .collect::<Vec<_>>();
        let first = consumables[0];
        let second = consumables.iter().copied()
            .find(|&item| garage.fitting.conflicting_consumables(&[first.to_int()], item.to_int()).unwrap().is_empty() && item != first)
            .expect("a second consumable");
        let third = consumables.iter().copied()
            .find(|&item| item != first && item != second
                && garage.fitting.conflicting_consumables(&[first.to_int(), second.to_int()], item.to_int()).unwrap().is_empty())
            .expect("a third consumable");
        let booster = artefacts_sorted(&garage).into_iter()
            .find(|artefact| artefact.equipment_type() == Some(EquipmentType::BattleBoosters) && garage.item_prices.get(&artefact.descr()).is_some_and(|price| ["credits", "gold"].contains(&price.currency) && price.amount > 0))
            .map(ArtefactDef::descr)
            .expect("a battle booster");
        garage.items_not_in_shop.remove(&booster);

        // A new vehicle carries none, and says so.
        assert!(garage.vehicles[0].setups.eqs().is_empty());
        let inventory = garage.inventory();
        assert_eq!(entry(entry(entry(&inventory, ItemType::Vehicle as i64), "eqs"), 1), &ints(&[]));
        assert_eq!(entry(entry(entry(&inventory, ItemType::Vehicle as i64), "boostersLayout"), 1), &Value::List(vec![ints(&[])]));

        // It draws on the stock only, which is empty.
        let layout = [first.to_int(), 0, second.to_int(), booster.to_int()];
        let request = EquipmentRequest::from_args(&equip_args(&layout)).unwrap();
        assert_eq!(garage.equip_equipments(&request).unwrap().unwrap_err(), Refusal::Failure("not enough items in the stock"));
        assert!(garage.vehicles[0].setups.eqs().is_empty());

        // The equipment bought is in the stock, which any type of item is sold from.
        let mut money = (garage.state.credits(), garage.state.gold());
        for item in [first, second, third, booster] {
            garage.buy_item(&BuyItemRequest::from_args(shop::REVISION, item.to_int(), 1, 0).unwrap()).unwrap().expect("a purchase");
            let price = price_of(&garage, item, 1);
            money = (money.0 - price.0, money.1 - price.1);
            assert_eq!(garage.state.item_count(item.to_int()), 1);
        }
        assert_eq!((garage.state.credits(), garage.state.gold()), money);

        // Fitted, it leaves the stock and shows in the vehicle's tables and its battle's
        // setups; the empty slot is `0`.
        let diff = garage.equip_equipments(&request).unwrap().expect("equipment fitted");
        assert_eq!(garage.vehicles[0].setups.eqs(), [first.to_int(), 0, second.to_int()]);
        assert_eq!(garage.vehicles[0].setups.boosters(), [booster.to_int()]);
        assert_eq!(garage.vehicles[0].battle_consumables(), [first.to_int(), second.to_int()]);
        let vehicle_tables = entry(section(&diff, "inventory"), ItemType::Vehicle as i64);
        assert_eq!(entry(entry(vehicle_tables, "eqs"), 1), &ints(&[first.to_int(), 0, second.to_int()]));
        assert_eq!(entry(entry(vehicle_tables, "eqsLayout"), 1), &Value::List(vec![ints(&[first.to_int(), 0, second.to_int()])]));
        assert_eq!(entry(entry(vehicle_tables, "boosters"), 1), &ints(&[booster.to_int()]));
        assert_eq!(entry(entry(vehicle_tables, "boostersLayout"), 1), &Value::List(vec![ints(&[booster.to_int()])]));
        assert_eq!(entry(entry(section(&diff, "inventory"), ItemType::Equipment as i64), first.to_int()), &Value::None);
        assert_eq!(garage.state.item_count(first.to_int()), 0);
        assert_eq!(garage.state.item_count(third.to_int()), 1);
        assert_eq!((garage.state.credits(), garage.state.gold()), money);
        let setups = garage.vehicles[0].setups();
        assert_eq!(entry(&setups, "eqsSetups"), &Value::List(vec![ints(&[first.to_int(), 0, second.to_int()])]));
        assert_eq!(entry(&setups, "boostersSetups"), &Value::List(vec![ints(&[booster.to_int()])]));

        // Requests that don't fit change nothing: the wrong number of slots, a booster in a
        // consumable's slot and the other way round, things that aren't equipment, and a
        // vehicle it doesn't have.
        let eqs = garage.vehicles[0].setups.clone();
        let wrong = [
            (equip_args(&[first.to_int(), second.to_int()]), Refusal::WrongArgs("the layout does not fit the slots")),
            (equip_args(&[booster.to_int(), 0, 0, 0]), Refusal::WrongArgs("not a consumable")),
            (equip_args(&[0, 0, 0, first.to_int()]), Refusal::WrongArgs("not a battle booster")),
            (equip_args(&[IntCompactDescr { id: 60_000, ..first }.to_int(), 0, 0, 0]), Refusal::WrongArgs("not an equipment")),
            (equip_args(&[garage.vehicles[0].descr.int_descr().to_int(), 0, 0, 0]), Refusal::WrongArgs("not an equipment")),
            ([9, 0, 0, 0, 0].to_vec(), Refusal::WrongArgs("no such vehicle")),
        ];
        for (args, refusal) in wrong {
            assert_eq!(garage.equip_equipments(&EquipmentRequest::from_args(&args).unwrap()).unwrap().unwrap_err(), refusal, "{args:?}");
        }
        assert_eq!(garage.vehicles[0].setups, eqs);

        // Swapping costs nothing, and emptying every slot gives all back to the stock.
        let swapped = EquipmentRequest::from_args(&equip_args(&[second.to_int(), 0, first.to_int(), booster.to_int()])).unwrap();
        garage.equip_equipments(&swapped).unwrap().expect("a swap");
        assert_eq!(garage.vehicles[0].setups.eqs(), [second.to_int(), 0, first.to_int()]);
        assert_eq!((garage.state.credits(), garage.state.gold()), money);
        let emptied = EquipmentRequest::from_args(&equip_args(&[0; 4])).unwrap();
        garage.equip_equipments(&emptied).unwrap().expect("equipment taken off");
        assert_eq!(garage.vehicles[0].setups.eqs(), [0, 0, 0]);
        for item in [first, second, third, booster] {
            assert_eq!(garage.state.item_count(item.to_int()), 1);
        }

        // Filling a vehicle in the shop's way uses the stock and buys what it lacks, with its
        // shells, all or nothing: too many shells fit nothing.
        let sale_third = garage.state.item_count(third.to_int());
        garage.state.remove_item(third.to_int(), sale_third).unwrap().unwrap();
        let shell = garage.vehicles[0].shell_descrs[0].to_int() as i32;
        let max_ammo = garage.vehicles[0].max_ammo as i32;
        let revision = shop::REVISION as i32;
        let first_cd = first.to_int() as i32;
        let third_cd = third.to_int() as i32;
        let over = [revision, 1, 2, shell, max_ammo + 1, 0, 8, -first_cd, 1, third_cd, 1, 0, 0, 0, 0];
        assert_eq!(garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&over).unwrap()).unwrap().unwrap_err(), Refusal::Failure("more shells than the gun holds"));
        assert_eq!(garage.vehicles[0].setups.eqs(), [0, 0, 0]);
        assert_eq!(garage.state.item_count(first.to_int()), 1);
        let credits = garage.state.credits();
        let fill = [revision, 1, 0, 0, 8, -first_cd, 1, third_cd, 1, 0, 0, 0, 0];
        let diff = garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&fill).unwrap()).unwrap().expect("a filled vehicle");
        assert_eq!(garage.vehicles[0].setups.eqs(), [first.to_int(), third.to_int(), 0]);
        assert_eq!(garage.state.credits(), credits - price_of(&garage, third, 1).0);
        assert_eq!(garage.state.item_count(first.to_int()), 0);
        assert_eq!(garage.state.item_count(second.to_int()), 1);
        assert_eq!(entry(entry(entry(section(&diff, "inventory"), ItemType::Vehicle as i64), "eqs"), 1), &ints(&[first.to_int(), third.to_int(), 0]));
        assert_eq!(entry(section(&diff, "stats"), "credits"), &Value::from(garage.state.credits()));
        assert_eq!(garage.state.gold(), money.1);

        // Buying and fitting at once: the equipment that can't go with the new one leaves.
        let credits = garage.state.credits();
        garage.state.remove_item(second.to_int(), 1).unwrap().unwrap();
        let buy = BuyAndEquipRequest::from_args(&[revision, second.to_int() as i32, 1, 2, 0, 0]).unwrap();
        garage.buy_and_equip_item(&buy).unwrap().expect("bought and fitted");
        assert_eq!(garage.vehicles[0].setups.eqs(), [first.to_int(), third.to_int(), second.to_int()]);
        assert_eq!(garage.state.credits(), credits - price_of(&garage, second, 1).0);
        // A battle booster goes in its own slot, after the consumables'; refused in a
        // consumable's, in a slot there is not, in a stale shop, and as an item of another kind.
        let buy_booster = BuyAndEquipRequest::from_args(&[revision, booster.to_int() as i32, 1, 3, 0, 0]).unwrap();
        garage.buy_and_equip_item(&buy_booster).unwrap().expect("a booster fitted");
        assert_eq!(garage.vehicles[0].setups.boosters(), [booster.to_int()]);

        // Auto Fill sends the shells and only the consumable slots, even with a booster mounted.
        let auto_fill = [revision, 1, 2, shell, 3, 0, 6, first_cd, 1, 0, 0, third_cd, 1];
        let auto_fill = LayoutRequest::from_set_and_fill_args(&auto_fill).unwrap();
        garage.fill_layouts(&auto_fill).unwrap().expect("auto-filled with the booster kept");
        assert_eq!(garage.vehicles[0].setups.shells(), [i64::from(shell), 3]);
        assert_eq!(garage.vehicles[0].setups.eqs(), [first.to_int(), 0, third.to_int()]);
        assert_eq!(garage.vehicles[0].setups.boosters(), [booster.to_int()]);
        assert_eq!(garage.state.item_count(booster.to_int()), 0);

        let in_wrong_slot = BuyAndEquipRequest::from_args(&[revision, booster.to_int() as i32, 1, 0, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&in_wrong_slot).unwrap().unwrap_err(), Refusal::WrongArgs("not a consumable"));
        let no_slot = BuyAndEquipRequest::from_args(&[revision, second.to_int() as i32, 1, 4, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&no_slot).unwrap().unwrap_err(), Refusal::WrongArgs("no such slot"));
        let stale = BuyAndEquipRequest::from_args(&[revision + 1, second.to_int() as i32, 1, 1, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&stale).unwrap().unwrap_err(), Refusal::ShopDesync);
        let shell_item = BuyAndEquipRequest::from_args(&[revision, shell, 1, 1, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&shell_item).unwrap().unwrap_err(), Refusal::WrongArgs("only equipment and optional devices are fitted"));

        // Consumables that can't go together: the one in place leaves when the other comes.
        let pair = consumables.iter().copied().find_map(|one| {
            consumables.iter().copied()
                .find(|&other| !garage.fitting.conflicting_consumables(&[one.to_int()], other.to_int()).unwrap().is_empty())
                .map(|other| (one, other))
        });
        if let Some((one, other)) = pair {
            let put_one = BuyAndEquipRequest::from_args(&[revision, one.to_int() as i32, 1, 0, 0, 0]).unwrap();
            garage.buy_and_equip_item(&put_one).unwrap().expect("one bought and fitted");
            let replace = BuyAndEquipRequest::from_args(&[revision, other.to_int() as i32, 1, 1, 0, 0]).unwrap();
            garage.buy_and_equip_item(&replace).unwrap().expect("the other bought and fitted");
            assert_eq!(garage.vehicles[0].setups.eqs()[0], 0);
            assert_eq!(garage.vehicles[0].setups.eqs()[1], other.to_int());
            assert!(garage.state.item_count(one.to_int()) >= 1);
            let together = equip_args(&[one.to_int(), other.to_int(), 0, booster.to_int()]);
            assert_eq!(
                garage.equip_equipments(&EquipmentRequest::from_args(&together).unwrap()).unwrap().unwrap_err(),
                Refusal::Failure("the equipment does not go with the equipment installed"),
            );
        }

        // A later session finds the equipment on the vehicle, its battle setups, the stock
        // and the balances.
        let later = later_session(&garage, &fs, &path);
        assert_eq!(later.vehicles[0].setups, garage.vehicles[0].setups);
        assert_eq!(later.vehicles[0].battle_consumables(), garage.vehicles[0].battle_consumables());
        assert_eq!(later.vehicles[0].setups(), garage.vehicles[0].setups());
        assert_eq!(later.inventory(), garage.inventory());
        assert_eq!((later.state.credits(), later.state.gold()), (garage.state.credits(), garage.state.gold()));

        fs::remove_file(&path).unwrap();

    }

    /// The command arguments of an optional device request on the first vehicle.
    fn device_args(device: i64, slot: i32, paid_removal: i32) -> [i32; 7] {
        [shop::REVISION as i32, 1, device as i32, slot, 0, paid_removal, 0]
    }

    /// The command arguments of a request to set the first vehicle's optional devices.
    fn sequence_args(devices: &[i64]) -> Vec<i32> {
        [shop::REVISION as i32, 1, devices.len() as i32].into_iter()
            .chain(devices.iter().map(|&device| device as i32))
            .collect()
    }

    /// Whether none of the game's optional devices can be taken off for free.
    fn all_devices_stay(garage: &Garage) -> bool {
        garage.fitting.catalog().artefacts()
            .filter(|artefact| artefact.descr().item_type == ItemType::OptionalDevice)
            .all(|artefact| !artefact.removable())
    }

    /// The optional device or equipment of this descriptor.
    fn artefact_of(garage: &Garage, item: IntCompactDescr) -> &ArtefactDef {
        garage.fitting.catalog().artefact(item).expect("an item of the game")
    }

    /// Whether the device can be installed beside each of these, whichever filter is asked.
    fn goes_with(garage: &Garage, device: &ArtefactDef, others: &[IntCompactDescr]) -> bool {
        others.iter().all(|&other| {
            device.fits_beside(artefact_of(garage, other)) && artefact_of(garage, other).fits_beside(device)
        })
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: the account buys optional devices,
    /// installs them in a vehicle's slots, which the vehicle's compact descriptor carries,
    /// refuses what its rules forbid, takes them off for free, destroys or pays for those
    /// that can't be, sets a whole layout, all or nothing, buying what it lacks, buys and
    /// installs at once, and finds all that in a later session.
    #[test]
    fn real_optional_devices() {

        let Some((mut garage, fs, path)) = real_garage("devices") else { return };
        let revision = shop::REVISION as i32;
        let slots = garage.vehicles[0].slots.clone();

        // Devices the shop sells, which fit the vehicle and go with each other. The game's
        // devices are all of the kind that can't be taken off, but for the first, which is made
        // one that can.
        let sold = artefacts_sorted(&garage).into_iter()
            .filter(|device| device.descr().item_type == ItemType::OptionalDevice)
            .filter(|device| sold_for_credits(&garage, device) && device.fits_vehicle(&slots))
            .map(ArtefactDef::descr)
            .collect::<Vec<_>>();
        let mut chosen: Vec<IntCompactDescr> = Vec::new();
        for &device in &sold {
            if goes_with(&garage, artefact_of(&garage, device), &chosen) && chosen.len() < 6 {
                chosen.push(device);
            }
        }
        assert_eq!(chosen.len(), 6, "six devices that go together");
        let one = chosen[0];
        let two = chosen[1];
        let three = chosen[2];
        let four = chosen[3];
        let five = chosen[4];
        let six = chosen[5];
        assert!(all_devices_stay(&garage));
        garage.fitting.catalog_mut().artefact_mut(one).unwrap().set_removable(true);

        // A device that can't be taken off, which costs gold to, a deluxe one, one for other
        // vehicles, and one similar to the first, whatever the shop sells.
        let all = artefacts_sorted(&garage).into_iter()
            .filter(|device| device.descr().item_type == ItemType::OptionalDevice)
            .map(ArtefactDef::descr)
            .collect::<Vec<_>>();
        let fixed = all.iter().copied()
            .find(|&item| {
                let device = artefact_of(&garage, item);
                !device.removable() && !device.deluxe() && device.modernized_level().is_none()
                    && device.fits_vehicle(&slots) && goes_with(&garage, device, &chosen)
            })
            .expect("a device that can't be taken off");
        let deluxe = all.iter().copied().find(|&item| {
            let device = artefact_of(&garage, item);
            device.deluxe() && !device.removable() && device.fits_vehicle(&slots) && goes_with(&garage, device, &chosen)
        });
        let alien = all.iter().copied()
            .find(|&item| {
                let device = artefact_of(&garage, item);
                !device.fits_vehicle(&slots) && goes_with(&garage, device, &chosen)
            })
            .expect("a device for other vehicles");
        let similar = all.iter().copied()
            .find(|&item| {
                let device = artefact_of(&garage, item);
                device.fits_vehicle(&slots) && item != one && !device.fits_beside(artefact_of(&garage, one))
            })
            .expect("a device similar to the first");        let equipment = IntCompactDescr { item_type: ItemType::Equipment, nation: 15, id: 1 }.to_int();

        // Nothing is installed, and the vehicle's descriptor wears none.
        assert!(garage.vehicles[0].setups.devices().is_empty());
        assert!(VehicleDescr::decode(&garage.vehicles[0].compact_descr()).unwrap().optional_devices.is_empty());

        // From an empty stock, nothing goes in; the devices bought are in the stock.
        let install_one = DeviceRequest::from_args(&device_args(one.to_int(), 0, 0)).unwrap();
        assert_eq!(garage.equip_optional_device(&install_one).unwrap().unwrap_err(), Refusal::Failure("not enough items in the stock"));
        for device in [one, two, three, four, five] {
            garage.buy_item(&BuyItemRequest::from_args(shop::REVISION, device.to_int(), 1, 0).unwrap()).unwrap().expect("a purchase");
        }
        let money = (garage.state.credits(), garage.state.gold());

        // Installed, it leaves the stock; the layout, the table and the descriptor say so. A
        // descriptor lists its slots from the last: the first slot's device is the last listed.
        let diff = garage.equip_optional_device(&install_one).unwrap().expect("a device installed");
        assert_eq!(garage.vehicles[0].setups.devices(), [one.to_int(), 0, 0]);
        let vehicle_tables = entry(section(&diff, "inventory"), ItemType::Vehicle as i64);
        assert_eq!(entry(entry(vehicle_tables, "devicesLayout"), 1), &Value::List(vec![ints(&[one.to_int(), 0, 0])]));
        assert_eq!(entry(entry(section(&diff, "inventory"), ItemType::OptionalDevice as i64), one.to_int()), &Value::None);
        assert_eq!(comp_descr(&diff).optional_devices, [None, None, Some(one.id)]);
        assert_eq!(garage.state.item_count(one.to_int()), 0);
        assert_eq!((garage.state.credits(), garage.state.gold()), money);

        // The others, in the other slots.
        garage.equip_optional_device(&DeviceRequest::from_args(&device_args(two.to_int(), 1, 0)).unwrap()).unwrap().expect("a device installed");
        let diff = garage.equip_optional_device(&DeviceRequest::from_args(&device_args(three.to_int(), 2, 0)).unwrap()).unwrap().expect("a device installed");
        assert_eq!(comp_descr(&diff).optional_devices, [Some(three.id), Some(two.id), Some(one.id)]);
        assert_eq!(garage.vehicles[0].setups.devices(), [one.to_int(), two.to_int(), three.to_int()]);
        let setups = garage.vehicles[0].setups();
        assert_eq!(entry(&setups, "devicesSetups"), &Value::List(vec![ints(&[one.to_int(), two.to_int(), three.to_int()])]));

        // What can't be: the same device twice, a slot there is not, a vehicle it does not
        // have, a stale shop, a demount kit, a device for other vehicles, a similar one, and
        // something that is not a device.
        let setups = garage.vehicles[0].setups.clone();
        garage.state.add_item(alien.to_int(), 1).unwrap().unwrap();
        garage.state.add_item(similar.to_int(), 1).unwrap().unwrap();
        let four_cd = four.to_int() as i32;
        let wrong = [
            (device_args(one.to_int(), 1, 0), Refusal::Failure("the device is already installed")),
            (device_args(four.to_int(), 3, 0), Refusal::WrongArgs("no such slot")),
            (device_args(four.to_int(), -1, 0), Refusal::WrongArgs("no such slot")),
            ([revision, 2, four_cd, 0, 0, 0, 0], Refusal::WrongArgs("no such vehicle")),
            ([revision + 1, 1, four_cd, 0, 0, 0, 0], Refusal::ShopDesync),
            ([revision, 1, four_cd, 0, 0, 0, 1], Refusal::Failure("the account has no demount kits")),
            (device_args(alien.to_int(), 0, 0), Refusal::Failure("the device is not for this vehicle")),
            (device_args(similar.to_int(), 2, 0), Refusal::Failure("a similar device is already installed")),
            (device_args(equipment, 0, 0), Refusal::WrongArgs("not an optional device")),
        ];
        for (args, refusal) in wrong {
            assert_eq!(garage.equip_optional_device(&DeviceRequest::from_args(&args).unwrap()).unwrap().unwrap_err(), refusal, "{args:?}");
        }
        assert_eq!(garage.vehicles[0].setups, setups);

        // Taken off for free, a device goes back to the stock; an empty slot has none to.
        let diff = garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 0)).unwrap()).unwrap().expect("a device taken off");
        assert_eq!(garage.vehicles[0].setups.devices(), [0, two.to_int(), three.to_int()]);
        assert_eq!(garage.state.item_count(one.to_int()), 1);
        assert_eq!(comp_descr(&diff).optional_devices, [Some(three.id), Some(two.id)]);
        assert_eq!(garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 0)).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the slot has no device"));

        // One that can't be taken off is destroyed if the client does not pay.
        garage.state.add_item(fixed.to_int(), 1).unwrap().unwrap();
        garage.equip_optional_device(&DeviceRequest::from_args(&device_args(fixed.to_int(), 0, 0)).unwrap()).unwrap().expect("a fixed device installed");
        assert_eq!(garage.vehicles[0].setups.devices()[0], fixed.to_int());
        garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 0)).unwrap()).unwrap().expect("a fixed device destroyed");
        assert_eq!(garage.state.item_count(fixed.to_int()), 0);
        assert_eq!(garage.vehicles[0].setups.devices()[0], 0);

        // And it is kept, for the gold of a removal of its kind, if it pays.
        garage.state.add_item(fixed.to_int(), 1).unwrap().unwrap();
        garage.equip_optional_device(&DeviceRequest::from_args(&device_args(fixed.to_int(), 0, 0)).unwrap()).unwrap().expect("a fixed device installed");
        let gold = garage.state.gold();
        garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 1)).unwrap()).unwrap().expect("a fixed device taken off for gold");
        assert_eq!(garage.state.gold(), gold - shop::PAID_REMOVAL_GOLD);
        assert_eq!(garage.state.item_count(fixed.to_int()), 1);

        // A deluxe device costs crystal, which the account does not have: it stays.
        if let Some(deluxe) = deluxe {
            garage.state.add_item(deluxe.to_int(), 1).unwrap().unwrap();
            garage.equip_optional_device(&DeviceRequest::from_args(&device_args(deluxe.to_int(), 0, 0)).unwrap()).unwrap().expect("a deluxe device installed");
            let refused = garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 1)).unwrap()).unwrap().unwrap_err();
            assert_eq!(refused, Refusal::Failure("not enough crystal to take the device off"));
            assert_eq!(garage.vehicles[0].setups.devices()[0], deluxe.to_int());
            garage.equip_optional_device(&DeviceRequest::from_args(&device_args(0, 0, 0)).unwrap()).unwrap().expect("a deluxe device destroyed");
        }

        // A whole layout, all or nothing: not too long, with no device twice, no similar ones
        // and none for other vehicles, whatever the shop's revision.
        let too_long = sequence_args(&[one.to_int(), two.to_int(), three.to_int(), four.to_int()]);
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&too_long).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("more devices than slots"));
        let twice = sequence_args(&[one.to_int(), two.to_int(), one.to_int()]);
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&twice).unwrap()).unwrap().unwrap_err(), Refusal::Failure("similar devices in the layout"));
        let alike = sequence_args(&[similar.to_int(), one.to_int(), 0]);
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&alike).unwrap()).unwrap().unwrap_err(), Refusal::Failure("similar devices in the layout"));
        let foreign = sequence_args(&[alien.to_int(), 0, 0]);
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&foreign).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the device is not for this vehicle"));
        let stale = [revision + 1, 1, 0];
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&stale).unwrap()).unwrap().unwrap_err(), Refusal::ShopDesync);

        // Out of money it does nothing at all, not even what the stock gives.
        let layout_before = garage.vehicles[0].setups.clone();
        let credits = garage.state.credits();
        let gold = garage.state.gold();
        let new_device = all.iter().copied()
            .filter(|&item| sold_for_credits(&garage, artefact_of(&garage, item)) && garage.state.item_count(item.to_int()) == 0)
            .find(|&device| device != six
                && garage.fitting.check_devices_sequence(&slots, &[device.to_int(), two.to_int(), three.to_int()]).is_ok()
                && garage.fitting.check_devices_sequence(&slots, &[device.to_int(), two.to_int(), one.to_int()]).is_ok())
            .expect("a device to buy");
        garage.state.change_stock(-(credits - 1), -gold, &[]).unwrap().unwrap();
        let broke = sequence_args(&[new_device.to_int(), two.to_int(), one.to_int()]);
        assert_eq!(garage.equip_opt_devs_sequence(&DeviceSequenceRequest::from_args(&broke).unwrap()).unwrap().unwrap_err(), Refusal::Failure("not enough money"));
        assert_eq!(garage.vehicles[0].setups, layout_before);
        assert_eq!(garage.state.item_count(one.to_int()), 1);
        assert_eq!(garage.state.item_count(new_device.to_int()), 0);
        garage.state.change_stock(credits - 1, gold, &[]).unwrap().unwrap();

        // With the money it buys the one it lacks, takes the one of the stock, and gives back
        // the device it drops.
        let (price_credits, price_gold) = price_of(&garage, new_device, 1);
        let apply = DeviceSequenceRequest::from_args(&sequence_args(&[new_device.to_int(), two.to_int(), one.to_int()])).unwrap();
        let diff = garage.equip_opt_devs_sequence(&apply).unwrap().expect("a layout applied");
        assert_eq!(garage.vehicles[0].setups.devices(), [new_device.to_int(), two.to_int(), one.to_int()]);
        assert_eq!((garage.state.credits(), garage.state.gold()), (credits - price_credits, gold - price_gold));
        assert_eq!(garage.state.item_count(one.to_int()), 0);
        assert_eq!(garage.state.item_count(three.to_int()), 0);
        assert_eq!(comp_descr(&diff).optional_devices, [Some(one.id), Some(two.id), Some(new_device.id)]);
        assert_eq!(entry(section(&diff, "stats"), "credits"), &Value::from(credits - price_credits));

        // A layout of fewer slots leaves the others empty.
        let short = DeviceSequenceRequest::from_args(&sequence_args(&[two.to_int()])).unwrap();
        garage.equip_opt_devs_sequence(&short).unwrap().expect("a short layout applied");
        assert_eq!(garage.vehicles[0].setups.devices(), [two.to_int(), 0, 0]);

        // Buying and installing at once, which can't put a device where it is, nor in a slot
        // there is not.
        garage.state.remove_item(four.to_int(), 1).unwrap().unwrap();
        let credits = garage.state.credits();
        let buy = BuyAndEquipRequest::from_args(&[revision, four_cd, 1, 2, 0, 0]).unwrap();
        garage.buy_and_equip_item(&buy).unwrap().expect("bought and installed");
        assert_eq!(garage.vehicles[0].setups.devices(), [two.to_int(), 0, four.to_int()]);
        assert_eq!(garage.state.credits(), credits - price_of(&garage, four, 1).0);
        let again = BuyAndEquipRequest::from_args(&[revision, four_cd, 1, 1, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&again).unwrap().unwrap_err(), Refusal::Failure("the device is already installed"));
        let no_slot = BuyAndEquipRequest::from_args(&[revision, five.to_int() as i32, 1, 3, 0, 0]).unwrap();
        assert_eq!(garage.buy_and_equip_item(&no_slot).unwrap().unwrap_err(), Refusal::WrongArgs("no such slot"));

        // A later session finds the devices, and the descriptor wearing them.
        let later = later_session(&garage, &fs, &path);
        assert_eq!(later.vehicles[0].setups, garage.vehicles[0].setups);
        assert_eq!(later.vehicles[0].compact_descr(), garage.vehicles[0].compact_descr());
        assert_eq!(later.inventory(), garage.inventory());
        assert_eq!(VehicleDescr::decode(&later.vehicles[0].compact_descr()).unwrap().optional_devices, [Some(four.id), None, Some(two.id)]);

        fs::remove_file(&path).unwrap();

    }

    /// An account of a French scout, whose definition gives it a post-progression tree, and
    /// the Russian A-20, which has none, with its kept state in this file if any, and its
    /// setup switching on or off.
    fn switching_garage(fs: &ResFilesystem, path: Option<&std::path::Path>, enabled: bool) -> Garage {

        let tech_tree = Arc::new(TechTree::load(fs).unwrap());
        let prices = ItemPrices::load(fs).unwrap();
        let defs = [
            VehicleDef::load(fs, "france", "F97_ELC_EVEN_90").unwrap(),
            VehicleDef::load(fs, "ussr", "R12_A-20").unwrap(),
        ];

        let state = AccountState::load(path).unwrap();

        Garage::new(fs, &defs, Events::default(), state, tech_tree, &prices).unwrap().with_setup_switching(enabled)

    }

    /// The diff's table of the vehicles of this name.
    fn vehicle_table<'a>(diff: &'a [(&'static str, Value)], name: &str) -> &'a Value {
        entry(entry(section(diff, "inventory"), ItemType::Vehicle as i64), name)
    }

    /// The optional devices the diff's compact descriptor of the first vehicle wears.
    fn worn_device_ids(diff: &[(&'static str, Value)]) -> Vec<u16> {
        comp_descr(diff).optional_devices.into_iter().flatten().collect()
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: with setup switching on, the
    /// vehicle that has a tree is given the two features, the setups it is on, and is
    /// elite; one that has no tree is not, and switching is refused for it. Off, none of it
    /// is sent.
    #[test]
    fn real_setup_features() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();

        let garage = switching_garage(&fs, None, true);
        let scout = garage.vehicles[0].descr.int_descr();
        let plain = garage.vehicles[1].descr.int_descr();
        assert!(garage.vehicles[0].has_post_progression_tree);
        assert!(!garage.vehicles[1].has_post_progression_tree);

        // The features' ids are those of the game's `features.xml`.
        let shells_feature = garage.post_progression_defs.feature_id("shells_consumables_switch").unwrap();
        let devices_feature = garage.post_progression_defs.feature_id("opt_dev_boosters_switch").unwrap();
        assert_eq!((shells_feature, devices_feature), (1, 2));
        assert_eq!(garage.battle_setup_features(&garage.vehicles[0]), BTreeMap::from([
            (SetupGroup::EquipmentAndShells, 0x13),
            (SetupGroup::DevicesAndBoosters, 0x23),
        ]));
        assert!(garage.battle_setup_features(&garage.vehicles[1]).is_empty());

        // Its `postProgression` is the vehicle type's `[unlocks, pairs, features, disabled
        // switches]`, of the scout alone, and every vehicle's `layoutIndexes` has both groups.
        let inventory = garage.inventory();
        let vehicles = entry(&inventory, ItemType::Vehicle as i64);
        let Value::Dict(rows) = entry(vehicles, "postProgression") else { panic!("no table") };
        assert_eq!(rows.len(), 1);
        assert_eq!(entry(entry(vehicles, "postProgression"), scout.to_int()), &Value::List(vec![
            Value::Set(BTreeSet::new()),
            Value::Dict(BTreeMap::new()),
            Value::Set(BTreeSet::from([Value::from(shells_feature), Value::from(devices_feature)])),
            Value::List(Vec::new()),
        ]));
        for vehicle in [1, 2] {
            assert_eq!(entry(entry(vehicles, "layoutIndexes"), vehicle), &wgtk::pickle!({1: 0, 2: 0}));
        }

        // The scout is elite, having no next vehicle to research; the A-20, which has
        // some to research, is not.
        assert!(garage.tech_tree.vehicle(plain).is_some_and(|vehicle| vehicle.next_vehicles().next().is_some()));
        assert!(garage.elite_vehicles().contains(&Value::from(scout.to_int())));
        assert!(!garage.elite_vehicles().contains(&Value::from(plain.to_int())));
        assert_eq!(entry(&garage.stats(), "eliteVehicles"), &Value::Set(garage.elite_vehicles()));

        // Only the scout may switch.
        let mut garage = garage;
        assert_eq!(garage.switch_layout(&SwitchLayoutRequest::from_args(2, 1, 1).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the vehicle has no setups to switch"));
        assert_eq!(garage.switch_layout(&SwitchLayoutRequest::from_args(3, 1, 1).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("no such vehicle"));
        assert_eq!(garage.toggle_switch_layout(&ToggleSwitchRequest::from_args(2, 2).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the vehicle has no setups to switch"));
        assert!(garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 1).unwrap()).unwrap().is_ok());

        // Off, which is how an account is until it is turned on, there are no features, no
        // elite vehicle and no switching.
        let mut off = switching_garage(&fs, None, false);
        assert!(!off.setup_switching());
        assert!(off.battle_setup_features(&off.vehicles[0]).is_empty());
        let inventory = off.inventory();
        assert_eq!(entry(entry(&inventory, ItemType::Vehicle as i64), "postProgression"), &Value::Dict(BTreeMap::new()));
        assert_eq!(entry(&off.stats(), "eliteVehicles"), &Value::Set(BTreeSet::new()));
        assert_eq!(off.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 1).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the vehicle has no setups to switch"));
        assert_eq!(off.toggle_switch_layout(&ToggleSwitchRequest::from_args(1, 1).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the vehicle has no setups to switch"));

    }

    /// With the game's `res` directory in `WGT_RES_PATH`: the scout switches both groups of
    /// setups, fills the second setups, finds the first ones as they were, toggles its
    /// prebattle switches, and finds the setups it is on, what each keeps and its battle's
    /// setups in a later session.
    #[test]
    fn real_setup_switching() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let path = std::env::temp_dir().join(format!("wot-garage-switching-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);

        let mut garage = switching_garage(&fs, Some(&path), true);
        let revision = shop::REVISION as i32;
        let slots = garage.vehicles[0].slots.clone();
        let scout = garage.vehicles[0].descr.int_descr();
        let default_shells = garage.vehicles[0].setups.shells().to_vec();
        assert!(!default_shells.is_empty());
        let installed_shells = VehicleSetups::layout_shell_counts(&default_shells)
            .filter(|&(_, count)| count > 0)
            .flat_map(|(item, count)| [item, count])
            .collect::<Vec<_>>();

        // The equipment slots of the first setup are fitted with a device and a consumable,
        // which the second setups do not have.
        let device = artefacts_sorted(&garage).into_iter()
            .filter(|device| device.descr().item_type == ItemType::OptionalDevice)
            .find(|device| sold_for_credits(&garage, device) && device.fits_vehicle(&slots))
            .map(ArtefactDef::descr)
            .expect("a device");
        let mut devices = vec![0; slots.device_slots()];
        devices[0] = device.to_int();
        let sequence = DeviceSequenceRequest::from_args(&sequence_args(&devices)).unwrap();
        garage.equip_opt_devs_sequence(&sequence).unwrap().expect("a device installed");
        assert_eq!(garage.vehicles[0].setups.devices(), devices);

        let consumable = artefacts_sorted(&garage).into_iter()
            .filter(|artefact| artefact.equipment_type() == Some(EquipmentType::Regular))
            .filter(|artefact| artefact.descr().item_type == ItemType::Equipment)
            .find(|artefact| sold_for_credits(&garage, artefact) && artefact.fits_vehicle(&slots))
            .map(ArtefactDef::descr)
            .expect("a consumable");
        let mut consumables = vec![0; slots.equipment_slots()];
        consumables[0] = consumable.to_int();
        garage.buy_item(&BuyItemRequest::from_args(revision.into(), consumable.to_int(), 1, 0).unwrap()).unwrap().expect("bought");
        let mut layout = consumables.clone();
        layout.resize(slots.equipment_slots() + slots.booster_slots(), 0);
        garage.equip_equipments(&EquipmentRequest::from_args(&equip_args(&layout)).unwrap()).unwrap().expect("fitted");
        assert_eq!(garage.vehicles[0].setups.eqs(), consumables);

        let first_devices = garage.vehicles[0].setups.devices().to_vec();
        let first_descr = garage.vehicles[0].compact_descr();

        // Switching the group of equipment and shells to its second setup: the setup it is
        // on, and what the vehicle then carries, which is nothing; the devices' group stays.
        let diff = garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 1).unwrap()).unwrap().expect("a switch");
        assert_eq!(entry(vehicle_table(&diff, "layoutIndexes"), 1), &wgtk::pickle!({1: 1, 2: 0}));
        assert_eq!(entry(vehicle_table(&diff, "shells"), 1), &ints(&installed_shells));
        assert_eq!(entry(vehicle_table(&diff, "eqs"), 1), &ints(&[consumable.to_int()]));
        assert_eq!(entry(vehicle_table(&diff, "eqsLayout"), 1), &Value::List(vec![ints(&consumables), ints(&[])]));
        let empty_boosters = vec![0; slots.booster_slots()];
        assert_eq!(entry(vehicle_table(&diff, "boostersLayout"), 1), &Value::List(vec![ints(&empty_boosters)]));
        assert_eq!(entry(vehicle_table(&diff, "devicesLayout"), 1), &Value::List(vec![ints(&first_devices)]));
        let Value::Dict(shells_layouts) = entry(vehicle_table(&diff, "shellsLayout"), 1) else { panic!("no shells layouts") };
        assert_eq!(shells_layouts.values().collect::<Vec<_>>(), [&Value::List(vec![ints(&default_shells), ints(&[])])]);
        assert_eq!(worn_device_ids(&diff), [device.id]);
        assert!(garage.vehicles[0].battle_ammo().iter().all(|&(_, count)| count == 0));

        // Filling the second setup reuses the installed shells and consumable.
        let credits = garage.state.credits();
        let shell = garage.vehicles[0].shell_descrs[0].to_int();
        assert!(garage.vehicles[0].setups.shells_layouts()[0].chunks_exact(2).any(|pair| pair[0] == shell && pair[1] >= 3));
        let fill = [revision, 1, 2, shell as i32, 3, 0, 0];
        garage.fill_layouts(&LayoutRequest::from_set_and_fill_args(&fill).unwrap()).unwrap().expect("filled");
        let mut second_layout = vec![0; slots.equipment_slots() + slots.booster_slots()];
        second_layout[1] = consumable.to_int();
        garage.equip_equipments(&EquipmentRequest::from_args(&equip_args(&second_layout)).unwrap()).unwrap().expect("fitted again");
        assert_eq!(garage.state.credits(), credits);

        assert_eq!(garage.vehicles[0].setups.shells_layouts(), [default_shells.clone(), vec![shell, 3]]);
        let mut second_consumables = vec![0; slots.equipment_slots()];
        second_consumables[1] = consumable.to_int();
        assert_eq!(garage.vehicles[0].setups.eqs_layouts(), [consumables.clone(), second_consumables.clone()]);
        assert_eq!(garage.state.item_count(consumable.to_int()), 0);
        assert_eq!(garage.vehicles[0].battle_ammo().iter().map(|&(_, count)| count).sum::<u32>(), 3);

        // Back to the first setup: it is as it was, and nothing came back to the stock.
        let diff = garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 0).unwrap()).unwrap().expect("a switch back");
        assert_eq!(entry(vehicle_table(&diff, "layoutIndexes"), 1), &wgtk::pickle!({1: 0, 2: 0}));
        assert_eq!(entry(vehicle_table(&diff, "shells"), 1), &ints(&installed_shells));
        assert_eq!(entry(vehicle_table(&diff, "eqs"), 1), &ints(&[consumable.to_int()]));
        assert_eq!(garage.state.item_count(consumable.to_int()), 0);

        // Taking it off either layout leaves it reserved by the other. Taking it off
        // the last layout returns exactly one copy, which can be fitted again.
        let empty = EquipmentRequest::from_args(&equip_args(&vec![0; second_layout.len()])).unwrap();
        garage.equip_equipments(&empty).unwrap().unwrap();
        assert_eq!(garage.state.item_count(consumable.to_int()), 0);
        garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 1).unwrap()).unwrap().unwrap();
        garage.equip_equipments(&empty).unwrap().unwrap();
        assert_eq!(garage.state.item_count(consumable.to_int()), 1);
        garage.equip_equipments(&EquipmentRequest::from_args(&equip_args(&second_layout)).unwrap()).unwrap().unwrap();
        garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 0).unwrap()).unwrap().unwrap();
        garage.equip_equipments(&EquipmentRequest::from_args(&equip_args(&layout)).unwrap()).unwrap().unwrap();
        assert_eq!(garage.state.item_count(consumable.to_int()), 0);

        // The devices' group, its second setup: no device, nor booster, while the first
        // keeps them.
        let diff = garage.switch_layout(&SwitchLayoutRequest::from_args(1, 2, 1).unwrap()).unwrap().expect("a devices switch");
        assert_eq!(entry(vehicle_table(&diff, "layoutIndexes"), 1), &wgtk::pickle!({1: 0, 2: 1}));
        assert_eq!(entry(vehicle_table(&diff, "devicesLayout"), 1), &Value::List(vec![ints(&first_devices), ints(&[])]));
        assert_eq!(entry(vehicle_table(&diff, "boosters"), 1), &ints(&[]));
        assert_eq!(entry(vehicle_table(&diff, "eqs"), 1), &ints(&[consumable.to_int()]));
        assert!(worn_device_ids(&diff).is_empty());
        assert!(garage.vehicles[0].setups.devices().is_empty());

        // The same optional device can be fitted to both layouts without another purchase.
        garage.equip_opt_devs_sequence(&sequence).unwrap().expect("a shared device fitted");
        assert_eq!(garage.vehicles[0].setups.devices(), first_devices);
        let empty_devices = DeviceSequenceRequest::from_args(&sequence_args(&vec![0; slots.device_slots()])).unwrap();
        garage.equip_opt_devs_sequence(&empty_devices).unwrap().expect("removed from the second layout");
        assert_eq!(garage.state.item_count(device.to_int()), 0);
        assert_eq!(garage.state.credits(), credits);

        let diff = garage.switch_layout(&SwitchLayoutRequest::from_args(1, 2, 0).unwrap()).unwrap().expect("a switch back");
        assert_eq!(worn_device_ids(&diff), [device.id]);
        assert_eq!(garage.vehicles[0].compact_descr(), first_descr);

        // The prebattle switches are toggled, the vehicle's `postProgression` entry is the
        // diff, whole: the disabled groups in the order they were disabled.
        let diff = garage.toggle_switch_layout(&ToggleSwitchRequest::from_args(1, 2).unwrap()).unwrap().expect("a toggle");
        let row = entry(vehicle_table(&diff, "postProgression"), scout.to_int());
        assert_eq!(row, &Value::List(vec![
            Value::Set(BTreeSet::new()),
            Value::Dict(BTreeMap::new()),
            Value::Set(BTreeSet::from([Value::from(1), Value::from(2)])),
            Value::List(vec![Value::from(2)]),
        ]));
        garage.toggle_switch_layout(&ToggleSwitchRequest::from_args(1, 1).unwrap()).unwrap().expect("a toggle");
        let diff = garage.toggle_switch_layout(&ToggleSwitchRequest::from_args(1, 2).unwrap()).unwrap().expect("a toggle back");
        let Value::List(row) = entry(vehicle_table(&diff, "postProgression"), scout.to_int()) else { panic!("no row") };
        assert_eq!(row[3], Value::List(vec![Value::from(1)]));

        // The battle gets both setups of each kind, and the setups the vehicle is on,
        // as the inventory has them.
        garage.switch_layout(&SwitchLayoutRequest::from_args(1, 1, 1).unwrap()).unwrap().expect("a switch");
        let setups = garage.vehicles[0].setups();
        assert_eq!(entry(&setups, "shellsSetups"), &Value::List(vec![ints(&default_shells), ints(&[shell, 3])]));
        assert_eq!(entry(&setups, "eqsSetups"), &Value::List(vec![ints(&consumables), ints(&second_consumables)]));
        assert_eq!(entry(&setups, "devicesSetups"), &Value::List(vec![ints(&first_devices), ints(&vec![0; slots.device_slots()])]));
        assert_eq!(garage.vehicles[0].setups_indexes(), wgtk::pickle!({1: 1, 2: 0}));

        // The battle can switch between the shells and the consumables of the two setups,
        // whichever is the one the vehicle is on.
        let first_ammo = garage.vehicles[0].shell_descrs.iter()
            .map(|descr| {
                let count = VehicleSetups::layout_shell_counts(&default_shells)
                    .filter(|&(carried, _)| carried == descr.to_int())
                    .map(|(_, count)| count)
                    .sum::<i64>();
                (descr.to_int(), count as u32)
            })
            .collect::<Vec<_>>();
        let second_ammo = garage.vehicles[0].shell_descrs.iter()
            .map(|descr| (descr.to_int(), if descr.to_int() == shell { 3 } else { 0 }))
            .collect::<Vec<_>>();
        assert_eq!(garage.vehicles[0].battle_setup_ammo(), [first_ammo, second_ammo.clone()]);
        assert_eq!(garage.vehicles[0].battle_ammo(), second_ammo);
        assert_eq!(garage.vehicles[0].battle_setup_consumables(), [vec![consumable.to_int()], vec![consumable.to_int()]]);
        assert_eq!(garage.vehicles[0].battle_consumables(), [consumable.to_int()]);

        // A later session finds it all: what each setup keeps, which they are on, and the
        // disabled switch.
        let later = switching_garage(&fs, Some(&path), true);
        assert_eq!(later.vehicles[0].setups, garage.vehicles[0].setups);
        assert_eq!(later.vehicles[0].setups.disabled_switches(), [SetupGroup::EquipmentAndShells]);
        assert_eq!(later.vehicles[0].setups_indexes(), wgtk::pickle!({1: 1, 2: 0}));
        assert_eq!(later.inventory(), garage.inventory());

        fs::remove_file(&path).unwrap();

    }

    /// With the game's `res` directory in `WGT_RES_PATH`: with setup switching on, an
    /// account's vehicle is elite once it has researched all the vehicles that follow it,
    /// and the research says so.
    #[test]
    fn real_elite_follows_research() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let tech_tree = Arc::new(TechTree::load(&fs).unwrap());
        let prices = ItemPrices::load(&fs).unwrap();

        let state = AccountState::load(None).unwrap();
        let mut garage = Garage::new(&fs, &[], Events::default(), state, Arc::clone(&tech_tree), &prices).unwrap().with_setup_switching(true);

        let root = tech_tree.roots().iter()
            .copied()
            .find(|root| tech_tree.vehicle(*root).is_some_and(|vehicle| vehicle.next_vehicles().next().is_some()))
            .expect("a root with a next vehicle");
        let indexes = (0..).map_while(|index| tech_tree.vehicle(root).unwrap().unlock_def(index).map(|_| index)).collect::<Vec<_>>();

        let diff = garage.buy_vehicle(&fs, root.to_int()).unwrap().expect("the root bought");
        assert!(!garage.elite_vehicles().contains(&Value::from(root.to_int())));
        assert_eq!(entry(section(&diff, "stats"), "eliteVehicles"), &Value::Set(BTreeSet::new()));

        let mut last = Vec::new();
        for _ in 0..8 {
            for &index in &indexes {
                if let Ok(diff) = garage.research(root.to_int(), index as i64).unwrap() {
                    last = diff;
                }
            }
        }

        assert!(garage.elite_vehicles().contains(&Value::from(root.to_int())));
        assert!(!last.is_empty());
        assert_eq!(entry(section(&last, "stats"), "eliteVehicles"), &Value::Set(garage.elite_vehicles()));

    }

    /// The bytes of an outfit of one paint on these apply areas.
    fn paint_outfit(id: u64, areas: u64) -> Vec<u8> {
        Outfit::empty()
            .with_component(OutfitComponent::new(OutfitComponentKind::Paint).with_item_id(id).with_place(areas))
            .encode()
    }

    /// Put these outfits, `(season, bytes)`, on the vehicle of this inventory id.
    fn apply(garage: &mut Garage, vehicle_id: i64, outfits: &[(i64, Vec<u8>)]) -> Result<Vec<(&'static str, Value)>, Refusal> {

        let ints = [1, vehicle_id].into_iter().chain(outfits.iter().map(|outfit| outfit.0)).collect::<Vec<_>>();
        let request = ApplyOutfitRequest::from_args(&ints, outfits.iter().map(|outfit| outfit.1.clone()).collect())?;

        garage.apply_outfit(&request).unwrap()

    }

    /// The customization table of an `inventory` section or value.
    fn customization<'a>(inventory: &'a Value) -> &'a Value {
        entry(inventory, ItemType::Customization as i64)
    }

    /// The count in a table of items, by type, id and key, `None` if there is none.
    fn item_entry<'a>(table: &'a Value, kind: CustomizationType, id: i64, key: i64) -> Option<&'a Value> {
        match entry(table, kind as i64) {
            Value::Dict(ids) => match ids.get(&Value::from(id))? {
                Value::Dict(keys) => keys.get(&Value::from(key)),
                _ => None,
            },
            other => panic!("not a dict: {other:?}"),
        }
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: outfits are put on a vehicle and
    /// charged for, items return to the account as they are taken off, the account buys,
    /// sells and is given items, refusals change nothing, and a later session reads it all.
    #[test]
    fn real_styling() {

        let Some((mut garage, fs, path)) = real_garage("styling") else { return };
        let vehicle = garage.vehicles[0].descr.int_descr().to_int();
        let paint = CustomizationType::Paint.descr(200).to_int();
        let empty = Value::Dict(BTreeMap::new());

        // A new account has the three tables of the customization, empty.
        let inventory = garage.inventory();
        for key in [1, 2, 4] {
            assert_eq!(entry(customization(&inventory), key), &empty);
        }

        let credits = garage.state.credits();
        let gold = garage.state.gold();

        // Paint 200 costs 20 gold a part, and the default is five parts: the whole is bought.
        let five = paint_outfit(200, 20753);
        let diff = apply(&mut garage, 1, &[(1, five.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 100);
        assert_eq!(garage.state.credits(), credits);
        let table = customization(section(&diff, "inventory"));
        assert_eq!(entry(entry(entry(table, 2), vehicle), 1), &Value::Bytes(five.clone()));
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Paint, 200, vehicle), Some(&Value::from(5)));
        assert_eq!(entry(table, 1), &empty);
        assert_eq!(entry(section(&diff, "stats"), "gold"), &Value::from(gold - 100));
        assert_eq!(garage.vehicle_outfits(1).get(&SeasonType::Winter), Some(&five));

        // The same again costs nothing.
        apply(&mut garage, 1, &[(1, five.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 100);

        // Fewer parts give the rest back to the account, unbound.
        let one = paint_outfit(200, 1);
        let diff = apply(&mut garage, 1, &[(1, one)]).unwrap();
        let table = customization(section(&diff, "inventory"));
        assert_eq!(garage.state.gold(), gold - 100);
        assert_eq!(garage.state.customization_count(paint, 0), 4);
        assert_eq!(item_entry(entry(table, 1), CustomizationType::Paint, 200, 0), Some(&Value::from(4)));
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Paint, 200, vehicle), Some(&Value::from(1)));

        // More parts take them from the account, for nothing.
        apply(&mut garage, 1, &[(1, paint_outfit(200, 1 + 16 + 256))]).unwrap();
        assert_eq!(garage.state.customization_count(paint, 0), 2);
        assert_eq!(garage.state.gold(), gold - 100);

        // An empty outfit takes the season's off: everything goes back.
        let diff = apply(&mut garage, 1, &[(1, Vec::new())]).unwrap();
        let table = customization(section(&diff, "inventory"));
        assert_eq!(entry(entry(table, 2), vehicle), &Value::None);
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Paint, 200, vehicle), Some(&Value::None));
        assert_eq!(garage.state.customization_count(paint, 0), 5);
        assert!(garage.vehicle_outfits(1).is_empty());

        // And they fit again, for nothing, leaving none in the account's stock.
        let diff = apply(&mut garage, 1, &[(1, five.clone()), (15, five.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 100 - 100);
        assert_eq!(garage.state.customization_count(paint, 0), 0);
        assert_eq!(item_entry(entry(customization(section(&diff, "inventory")), 1), CustomizationType::Paint, 200, 0), Some(&Value::None));
        assert_eq!(garage.vehicle_outfits(1).len(), 2);
        apply(&mut garage, 1, &[(15, Vec::new())]).unwrap();
        assert_eq!(garage.state.customization_count(paint, 0), 5);

        // Refusals change nothing.
        let outfits = garage.vehicle_outfits(1);
        let stock = garage.state.customization_items().collect::<Vec<_>>();
        assert_eq!(apply(&mut garage, 9, &[(1, five.clone())]), Err(Refusal::WrongArgs("no such vehicle")));
        assert_eq!(apply(&mut garage, 1, &[(1, paint_outfit(60_000, 20753))]), Err(Refusal::WrongArgs("the outfit names an item the game does not have")));
        assert_eq!(apply(&mut garage, 1, &[(1, vec![0x04, 0x10, 0x80, 0x01])]), Err(Refusal::Failure("the item is not for sale")));
        assert!(matches!(apply(&mut garage, 1, &[(1, vec![0x04, 0x10])]), Err(Refusal::WrongArgs(_))));
        assert!(matches!(apply(&mut garage, 1, &[(3, five.clone())]), Err(Refusal::WrongArgs("no such season"))));

        // Too little money: nothing is applied, no diff is made, and the account is as it was.
        let camouflage = garage.customization.items()
            .filter(|item| CustomizationType::of(item.descr()) == Some(CustomizationType::Camouflage))
            .filter(|item| !item.not_in_shop() && item.price().is_some_and(|price| price.amount > 0 && price.currency != "crystal"))
            .map(|item| item.descr())
            .min_by_key(|descr| descr.id)
            .expect("a camouflage for sale");
        let camouflage_outfit = Outfit::empty()
            .with_component(OutfitComponent::new(OutfitComponentKind::Camouflage).with_item_id(u64::from(camouflage.id)))
            .encode();
        let (credits, gold) = (garage.state.credits(), garage.state.gold());
        garage.state.change_stock(1 - credits, 1 - gold, &[]).unwrap().unwrap();
        assert_eq!(apply(&mut garage, 1, &[(2, camouflage_outfit.clone())]), Err(Refusal::Failure("not enough money")));
        assert_eq!((garage.state.credits(), garage.state.gold()), (1, 1));
        assert_eq!(garage.vehicle_outfits(1), outfits);
        assert_eq!(garage.state.customization_items().collect::<Vec<_>>(), stock);
        garage.state.change_stock(credits - 1, gold - 1, &[]).unwrap().unwrap();

        // With the money, the camouflage is bought for its three parts, and the account's
        // balance is the price, in the currency it names, three times.
        let price = garage.customization.item(camouflage).unwrap().price().unwrap();
        let before = (garage.state.credits(), garage.state.gold());
        apply(&mut garage, 1, &[(2, camouflage_outfit.clone())]).unwrap();
        let spent = (before.0 - garage.state.credits(), before.1 - garage.state.gold());
        assert_eq!(spent, if price.currency == "credits" { (3 * price.amount, 0) } else { (0, 3 * price.amount) });
        assert_eq!(garage.vehicle_outfits(1).len(), 2);
        apply(&mut garage, 1, &[(2, Vec::new())]).unwrap();
        assert_eq!(garage.state.customization_count(camouflage.to_int(), 0), 3);

        // Buying: the account pays the price of each, and nothing is bought that is not for
        // sale, nor beyond its money, nor for a vehicle it does not have.
        let gold = garage.state.gold();
        let paint_arg = paint as i32;
        let diff = garage.buy_customizations(&BuyCustomizationRequest::from_args(&[1, 0, paint_arg, 3]).unwrap()).unwrap().expect("a purchase");
        assert_eq!(garage.state.gold(), gold - 60);
        assert_eq!(garage.state.customization_count(paint, 0), 8);
        assert_eq!(item_entry(entry(customization(section(&diff, "inventory")), 1), CustomizationType::Paint, 200, 0), Some(&Value::from(8)));
        assert_eq!(entry(section(&diff, "stats"), "gold"), &Value::from(gold - 60));
        let style = CustomizationType::Style.descr(128).to_int() as i32;
        assert_eq!(garage.buy_customizations(&BuyCustomizationRequest::from_args(&[1, 0, style, 1]).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the item is not for sale"));
        assert_eq!(garage.buy_customizations(&BuyCustomizationRequest::from_args(&[1, 0, paint_arg, 1_000_000]).unwrap()).unwrap().unwrap_err(), Refusal::Failure("not enough money"));
        assert_eq!(garage.buy_customizations(&BuyCustomizationRequest::from_args(&[1, 7, paint_arg, 1]).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("no such vehicle"));
        let unknown = CustomizationType::Paint.descr(60_000).to_int() as i32;
        assert_eq!(garage.buy_customizations(&BuyCustomizationRequest::from_args(&[1, 0, unknown, 1]).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("the game has no such item"));
        assert_eq!(garage.state.gold(), gold - 60);

        // Selling: as many as the account has, for half the price in credits (a gold being
        // 400 credits), and none it has not.
        let credits = garage.state.credits();
        let (diff, sold) = garage.sell_customizations(&SellCustomizationRequest::from_args(paint, 3, 0).unwrap()).unwrap().expect("a sale");
        assert_eq!(sold, 3);
        assert_eq!(garage.state.credits(), credits + 3 * 4000);
        assert_eq!(entry(section(&diff, "stats"), "credits"), &Value::from(credits + 12_000));
        assert_eq!(item_entry(entry(customization(section(&diff, "inventory")), 1), CustomizationType::Paint, 200, 0), Some(&Value::from(5)));
        let (_, sold) = garage.sell_customizations(&SellCustomizationRequest::from_args(paint, 99, 0).unwrap()).unwrap().expect("a sale");
        assert_eq!(sold, 5);
        assert_eq!(garage.state.customization_count(paint, 0), 0);
        let (diff, _) = garage.sell_customizations(&SellCustomizationRequest::from_args(camouflage.to_int(), 1, vehicle).unwrap()).unwrap().expect("a sale");
        assert_eq!(item_entry(entry(customization(section(&diff, "inventory")), 1), CustomizationType::Camouflage, i64::from(camouflage.id), 0), Some(&Value::from(2)));
        assert_eq!(garage.sell_customizations(&SellCustomizationRequest::from_args(paint, 1, 0).unwrap()).unwrap().unwrap_err(), Refusal::Failure("the account does not have the item"));
        let unknown_item = CustomizationType::Paint.descr(60_000).to_int();
        assert_eq!(garage.sell_customizations(&SellCustomizationRequest::from_args(unknown_item, 1, 0).unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("the game has no such item"));

        // Being given items: a style that is not for sale, worn through two seasons as one item,
        // and a stat tracker, which stays with the vehicle it is given for.
        let style_item = CustomizationType::Style.descr(128).to_int();
        let tracker = CustomizationType::StatTracker.descr(1).to_int();
        garage.grant_customization(&GrantCustomizationRequest::from_args(128, 1, 0, "4").unwrap()).unwrap().expect("a style");
        garage.grant_customization(&GrantCustomizationRequest::from_args(1, 2, vehicle, "13").unwrap()).unwrap().expect("trackers");
        assert_eq!(garage.grant_customization(&GrantCustomizationRequest::from_args(60_000, 1, 0, "1").unwrap()).unwrap().unwrap_err(), Refusal::WrongArgs("the game has no such item"));
        assert_eq!(garage.state.customization_count(style_item, 0), 1);
        assert_eq!(garage.state.customization_count(tracker, vehicle), 2);

        let credits = garage.state.credits();
        let gold = garage.state.gold();
        let style_outfit = vec![0x04, 0x10, 0x80, 0x01];
        let diff = apply(&mut garage, 1, &[(1, style_outfit.clone()), (15, style_outfit.clone())]).unwrap();
        assert_eq!((garage.state.credits(), garage.state.gold()), (credits, gold));
        assert_eq!(garage.state.customization_count(style_item, 0), 0);
        let table = customization(section(&diff, "inventory"));
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Style, 128, vehicle), Some(&Value::from(1)));
        assert_eq!(entry(entry(entry(table, 2), vehicle), 15), &Value::Bytes(style_outfit.clone()));

        apply(&mut garage, 1, &[(15, Vec::new())]).unwrap();
        assert_eq!(garage.state.customization_count(style_item, 0), 0, "the style is still worn in winter");
        apply(&mut garage, 1, &[(1, Vec::new())]).unwrap();
        assert_eq!(garage.state.customization_count(style_item, 0), 1);

        let tracker_outfit = Outfit::empty()
            .with_component(OutfitComponent::new(OutfitComponentKind::StatTracker).with_item_id(1))
            .encode();
        assert_eq!(tracker_outfit, [0x04, 0x80, 0x20, 0x01, 0x01, 0x01]);
        apply(&mut garage, 1, &[(15, tracker_outfit)]).unwrap();
        assert_eq!(garage.state.customization_count(tracker, vehicle), 1);
        apply(&mut garage, 1, &[(15, Vec::new())]).unwrap();
        assert_eq!(garage.state.customization_count(tracker, vehicle), 2, "the tracker goes back to its vehicle");
        assert_eq!(garage.state.customization_count(tracker, 0), 0);

        // What the battle puts on the vehicle: the season's paint on the hull and the common one
        // on the turret, as one component of the same paint on both.
        apply(&mut garage, 1, &[(1, paint_outfit(200, 16)), (15, paint_outfit(200, 256))]).unwrap();
        let outfits = garage.vehicle_outfits(1);
        let battle = Outfit::for_battle(outfits.get(&SeasonType::Winter).map(Vec::as_slice), outfits.get(&SeasonType::All).map(Vec::as_slice));
        assert_eq!(battle, paint_outfit(200, 16 + 256));

        // The auto equip of styles is a vehicle setting the client may set.
        garage.change_vehicle_setting(&VehicleSettingRequest::from_args(1, 256, 1)).unwrap().expect("the setting");
        assert_eq!(garage.vehicles[0].setups.settings(), 14 | 256);

        // A later session reads it all again.
        let later = later_session(&garage, &fs, &path);
        assert_eq!(customization(&later.inventory()), customization(&garage.inventory()));
        assert_eq!(later.vehicle_outfits(1), garage.vehicle_outfits(1));
        assert_eq!(later.state.customization_items().collect::<Vec<_>>(), garage.state.customization_items().collect::<Vec<_>>());

        fs::remove_file(&path).unwrap();

    }

    /// The bytes of the outfit of a style with these parts changed over it, as the client
    /// sends them.
    fn styled_outfit(style: u64, parts: &[OutfitComponent]) -> Vec<u8> {

        let mut outfit = Outfit::empty().with_style(style);
        for part in parts {
            outfit = outfit.with_component(part.clone());
        }

        outfit.encode()

    }

    /// A paint put over a style on every area, as an editable style applies it.
    fn swapped_paint(id: u64) -> OutfitComponent {
        OutfitComponent::new(OutfitComponentKind::Paint).with_item_id(id).with_place(30583)
    }

    /// With the game's `res` directory in `WGT_RES_PATH`: over the editable style 128, the
    /// account is charged the style once and each part that differs from the style's own
    /// outfit by season, those it owns being used first, nothing being charged for the style
    /// as it is, and a refusal changing nothing.
    #[test]
    fn real_styled_parts() {

        let Some((mut garage, fs, path)) = real_garage("styled-parts") else { return };
        let vehicle = garage.vehicles[0].descr.int_descr().to_int();
        let style_item = CustomizationType::Style.descr(128).to_int();
        let paint_item = CustomizationType::Paint.descr(200).to_int();

        let price = garage.customization.item(CustomizationType::Paint.descr(200)).unwrap().price().unwrap();
        assert_eq!((price.currency, price.amount), ("gold", 20), "paint 200 costs 20 gold a part");

        let bare = styled_outfit(128, &[]);
        let swapped = styled_outfit(128, &[swapped_paint(200)]);
        let gold = garage.state.gold();
        let credits = garage.state.credits();

        garage.grant_customization(&GrantCustomizationRequest::from_args(128, 1, 0, "4").unwrap()).unwrap().expect("a style");

        // The style as it is, in the three seasons and the common one: no money, and the style
        // is the only item the vehicle wears.
        let seasons = [(1, bare.clone()), (2, bare.clone()), (4, bare.clone()), (15, bare.clone())];
        let diff = apply(&mut garage, 1, &seasons).unwrap();
        assert_eq!((garage.state.credits(), garage.state.gold()), (credits, gold));
        assert_eq!(garage.state.customization_count(style_item, 0), 0);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1)]));
        assert_eq!(item_entry(entry(customization(section(&diff, "inventory")), 4), CustomizationType::Style, 128, vehicle), Some(&Value::from(1)));

        // A paint other than the style's, on the winter outfit: one part, at its price, taken
        // by the vehicle for good: it is worn, not in the stock.
        let diff = apply(&mut garage, 1, &[(1, swapped.clone())]).unwrap();
        assert_eq!((garage.state.credits(), garage.state.gold()), (credits, gold - 20));
        assert_eq!(entry(section(&diff, "stats"), "gold"), &Value::from(gold - 20));
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1), (paint_item, 1)]));
        assert_eq!(garage.state.customization_count(paint_item, 0), 0);
        let table = customization(section(&diff, "inventory"));
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Paint, 200, vehicle), Some(&Value::from(1)));
        assert_eq!(entry(entry(entry(table, 2), vehicle), 1), &Value::Bytes(swapped.clone()));

        // The same again is free, and so is the style as it is in the other seasons.
        apply(&mut garage, 1, &[(1, swapped.clone()), (4, bare.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 20);

        // Taken off, the part goes back to the account's stock, unbound, and the vehicle no
        // longer wears it; put on again, it is the stock's that is used, for nothing.
        let diff = apply(&mut garage, 1, &[(1, bare.clone())]).unwrap();
        let table = customization(section(&diff, "inventory"));
        assert_eq!(garage.state.gold(), gold - 20);
        assert_eq!(garage.state.customization_count(paint_item, 0), 1);
        assert_eq!(item_entry(entry(table, 1), CustomizationType::Paint, 200, 0), Some(&Value::from(1)));
        assert_eq!(item_entry(entry(table, 4), CustomizationType::Paint, 200, vehicle), Some(&Value::None));
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1)]));

        apply(&mut garage, 1, &[(1, swapped.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 20);
        assert_eq!(garage.state.customization_count(paint_item, 0), 0);

        // The same part in two seasons is charged in each, the account having none left.
        apply(&mut garage, 1, &[(1, bare.clone())]).unwrap();
        garage.sell_customizations(&SellCustomizationRequest::from_args(paint_item, 1, 0).unwrap()).unwrap().expect("a sale");
        let gold = garage.state.gold();
        apply(&mut garage, 1, &[(1, swapped.clone()), (2, swapped.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 40);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1), (paint_item, 2)]));

        // A worn part is not the account's to sell.
        let sale = garage.sell_customizations(&SellCustomizationRequest::from_args(paint_item, 1, 0).unwrap()).unwrap();
        assert_eq!(sale.unwrap_err(), Refusal::Failure("the account does not have the item"));

        // Taking one season's off gives one back, the other keeps its own.
        apply(&mut garage, 1, &[(2, bare.clone())]).unwrap();
        assert_eq!(garage.state.customization_count(paint_item, 0), 1);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1), (paint_item, 1)]));

        // The account's stock is used before anything is bought, in all three seasons: it has
        // one, so two parts are bought.
        let gold = garage.state.gold();
        apply(&mut garage, 1, &[(2, swapped.clone()), (4, swapped.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold - 20 * 2 + 20 * 1);
        assert_eq!(garage.state.customization_count(paint_item, 0), 0);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1), (paint_item, 3)]));

        // Parts bound to the vehicle go before those that are not.
        apply(&mut garage, 1, &[(1, bare.clone()), (2, bare.clone()), (4, bare.clone())]).unwrap();
        assert_eq!(garage.state.customization_count(paint_item, 0), 3);
        garage.grant_customization(&GrantCustomizationRequest::from_args(200, 1, vehicle, "1").unwrap()).unwrap().expect("a bound paint");
        let gold = garage.state.gold();
        apply(&mut garage, 1, &[(1, swapped.clone()), (2, swapped.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold);
        assert_eq!(garage.state.customization_count(paint_item, vehicle), 0);
        assert_eq!(garage.state.customization_count(paint_item, 0), 2);

        // Parts of the common outfit and of the event season are not charged, as the client
        // does not bill them over a style.
        apply(&mut garage, 1, &[(1, bare.clone()), (2, bare.clone())]).unwrap();
        let gold = garage.state.gold();
        apply(&mut garage, 1, &[(8, swapped.clone()), (15, swapped.clone())]).unwrap();
        assert_eq!(garage.state.gold(), gold);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1)]));
        apply(&mut garage, 1, &[(8, Vec::new()), (15, bare.clone())]).unwrap();

        // A part that exists only in a style is free, and no stock of the account.
        let style_only = garage.customization.items()
            .filter(|item| item.style_only() && CustomizationType::of(item.descr()) == Some(CustomizationType::Paint))
            .map(|item| item.descr())
            .min_by_key(|descr| descr.id)
            .expect("a paint that belongs to a style only");
        let (credits, gold) = (garage.state.credits(), garage.state.gold());
        apply(&mut garage, 1, &[(1, styled_outfit(128, &[swapped_paint(u64::from(style_only.id))]))]).unwrap();
        assert_eq!((garage.state.credits(), garage.state.gold()), (credits, gold));
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1)]));
        apply(&mut garage, 1, &[(1, bare.clone())]).unwrap();

        // A refusal changes nothing: an item the game does not have, a part not for sale, and
        // too little money, in which case there is no diff either.
        let outfits = garage.vehicle_outfits(1);
        let stock = garage.state.customization_items().collect::<Vec<_>>();
        let balances = (garage.state.credits(), garage.state.gold());

        let unknown = styled_outfit(128, &[swapped_paint(60_000)]);
        assert_eq!(apply(&mut garage, 1, &[(1, unknown)]), Err(Refusal::WrongArgs("the outfit names an item the game does not have")));

        let not_for_sale = garage.customization.items()
            .filter(|item| !item.style_only() && item.not_in_shop() && CustomizationType::of(item.descr()) == Some(CustomizationType::Paint))
            .map(|item| item.descr())
            .min_by_key(|descr| descr.id)
            .expect("a paint that is not for sale");
        let hidden = styled_outfit(128, &[swapped_paint(u64::from(not_for_sale.id))]);
        assert_eq!(apply(&mut garage, 1, &[(1, hidden)]), Err(Refusal::Failure("the item is not for sale")));

        let owned = garage.state.customization_count(paint_item, 0);
        garage.sell_customizations(&SellCustomizationRequest::from_args(paint_item, owned, 0).unwrap()).unwrap().expect("a sale");
        let stock_without = garage.state.customization_items().collect::<Vec<_>>();
        let balances_without = (garage.state.credits(), garage.state.gold());
        garage.state.change_stock(1 - balances_without.0, 1 - balances_without.1, &[]).unwrap().unwrap();
        assert_eq!(apply(&mut garage, 1, &[(1, swapped.clone())]), Err(Refusal::Failure("not enough money")));
        assert_eq!((garage.state.credits(), garage.state.gold()), (1, 1));
        assert_eq!(garage.vehicle_outfits(1), outfits);
        assert_eq!(garage.state.customization_items().collect::<Vec<_>>(), stock_without);
        assert_eq!(garage.worn_items(vehicle), BTreeMap::from([(style_item, 1)]));
        garage.state.change_stock(balances_without.0 - 1, balances_without.1 - 1, &[]).unwrap().unwrap();
        assert_ne!(stock, stock_without);
        assert_ne!(balances, balances_without);

        // A style that names items the lists do not have still applies as it is.
        garage.grant_customization(&GrantCustomizationRequest::from_args(994, 1, 0, "4").unwrap()).unwrap().expect("a style");
        apply(&mut garage, 1, &[(2, styled_outfit(994, &[]))]).unwrap();

        // A later session reads what the vehicle wears again.
        apply(&mut garage, 1, &[(1, swapped.clone())]).unwrap();
        let later = later_session(&garage, &fs, &path);
        assert_eq!(customization(&later.inventory()), customization(&garage.inventory()));
        assert_eq!(later.worn_items(vehicle), garage.worn_items(vehicle));
        assert_eq!(garage.worn_items(vehicle).get(&paint_item), Some(&1));

        fs::remove_file(&path).unwrap();

    }

}
