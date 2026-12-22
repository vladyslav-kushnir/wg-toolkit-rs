//! The data Holiday Ops, the client's Christmas event, reads: what the account holds of it
//! (`holidayOps` in the account sync) and the event's configs (`ho_config` in the server
//! settings). The shapes are those the client's own readers expect, see
//! `holiday_ops_common.configs` and `holiday_ops.requester`; the values are our own, there
//! being no quests, toys or resources behind them yet.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use wgtk::pickle::Value;

use super::customization_object::CustomizationObject;
use super::toy_catalog::ToyCatalog;
use super::state::AccountState;
use super::refusal::Refusal;


/// Number of decoration slots in the client's `ho27/slots.xml`, indexed from 0.
const SLOTS: usize = 24;
/// The client's `INVALID_TOY_ID`, the toy of a slot with none hung.
const DEFAULT_TOY: i64 = -1;
/// The unseen flag of a toy that was seen: the client's count of unseen ones is the flag
/// shifted down a bit, and a flag above zero in a diff makes it play its new toys
/// animation.
const TOY_SEEN: i64 = 0;
/// The unseen flag of a toy the account has not seen yet: one of it is unseen, which the
/// client marks on its slot.
const TOY_NEW: i64 = 1 << 1;
/// How many seconds there are in a day.
const SECONDS_IN_DAY: i64 = 24 * 60 * 60;
/// How many seconds after midnight UTC a game day starts, the `starting_time_of_a_new_game_day`
/// of the regional settings the client reads. Our choice.
pub const GAME_DAY_START: i64 = 4 * 60 * 60;
/// The cumulative atmosphere points each of the ten atmosphere levels (the client's
/// `MAX_ATMOSPHERE_LVL`) takes, the first being the level an account starts at: the
/// "Points Required for Each Festive Atmosphere Level" table of the official Holiday Ops 2027
/// event guide.
const ATMOSPHERE_LEVEL_LIMITS: [i64; 10] = [0, 10, 20, 30, 40, 60, 80, 100, 120, 150];
/// The level every customization object starts at. Our choice: the client's own minimum is 0,
/// where its toy bar is hidden and the first upgrade shows it, but it froze on that upgrade, so
/// an account starts with the first level done, its points included (the 15 of the three
/// objects), and four upgrades left on each object.
const OBJECT_START_LEVEL: i64 = 1;
/// How many levels a customization object has, the first included.
const OBJECT_LEVELS: i64 = 6;
/// The highest level of a customization object, the client's `MAX_LEVEL` of its object
/// markers, which the levels above reach.
const OBJECT_MAX_LEVEL: i64 = OBJECT_LEVELS - 1;
/// The atmosphere points reaching each level of an object gives, by level: the "Point
/// Distribution for Customization Objects" table of the official Holiday Ops 2027 event
/// guide, the same for each of the three objects.
const OBJECT_LEVEL_POINTS: [i64; 6] = [0, 5, 5, 10, 10, 20];
/// The `resourceConverterCoefficients` of the converter: it takes the first number of a
/// resource for the second number of another, "50 to 40" in the official Holiday Ops
/// event guide.
const RESOURCE_CONVERTER_COEFFICIENTS: [i64; 2] = [50, 40];
/// The hangar name of an account that did not choose one: title 1 and description 1, the
/// mask being the description's id over the title's. Our choice.
const DEFAULT_HANGAR_NAME_MASK: i64 = (1 << HANGAR_NAME_ID_BITS) | 1;
/// How many titles and descriptions a hangar name is chosen among. Our choice.
const HANGAR_NAME_CHOICES: i64 = 10;
/// The token the client asks for once it has shown the account its hangar name, and
/// whose presence ends the intro. Our choice.
pub const HANGAR_NAME_SET_TOKEN: &str = "ho27:hangarNameSet";
/// The token whose presence shows the edit button of the hangar name in the client's
/// menu. The account always holds it, so the name can be changed again. Our choice.
pub const HANGAR_NAME_REROLL_TOKEN: &str = "ho27:hangarNameReroll";
/// The command setting the account's hangar name, whose argument is its mask: the client's
/// `CMD_HOLIDAY_OPS_SET_HANGAR_NAME_MASK`, from `ho_account_commands`.
pub const CMD_SET_HANGAR_NAME_MASK: i16 = 20182;
/// The command raising a customization object one level, whose argument is the object's
/// name: the client's `CMD_HOLIDAY_OPS_UPGRADE_OBJECT_LEVEL`, from `ho_account_commands`.
pub const CMD_UPGRADE_OBJECT_LEVEL: i16 = 20180;
/// The command hanging a toy in a slot, whose arguments are the slot's id and the toy's:
/// the client's `CMD_HOLIDAY_OPS_SLOT_FILL`, from `ho_account_commands`.
pub const CMD_HANG_TOY: i16 = 20161;
/// The command marking the toys of a slot as seen, whose argument is the slot's id: the
/// client's `CMD_HOLIDAY_OPS_SEE_INVENTORY_TOYS`, from `ho_account_commands`.
pub const CMD_SEE_TOYS: i16 = 20167;
/// The command collecting the day's resources, whose argument is `1`: the client's
/// `CMD_HOLIDAY_OPS_MANUAL_RESOURCE_COLLECTING`, from `ho_account_commands`.
pub const CMD_COLLECT_RESOURCES: i16 = 20184;
/// The command choosing the experience bonus, whose argument is the choice's id: the client's
/// `CMD_HOLIDAY_OPS_CHOOSE_XP_BONUS`, from `ho_account_commands`.
pub const CMD_CHOOSE_XP_BONUS: i16 = 20177;
/// The command converting resources, whose arguments are the indexes of the resource given
/// and of the one received, then the amount given: the client's
/// `CMD_HOLIDAY_OPS_CONVERT_RESOURCES`, from `ho_account_commands`.
pub const CMD_CONVERT_RESOURCES: i16 = 20179;
/// The developer command adding resources, whose arguments are the amount and the resource's
/// index: the client's `CMD_HOLIDAY_OPS_ADD_RESOURCES_DEV`, from `ho_account_commands`.
pub const CMD_ADD_RESOURCES_DEV: i16 = 20186;
/// The developer command adding toys, whose argument is a list of `slot id, toy id, count`:
/// the client's `CMD_HOLIDAY_OPS_ADD_TOYS_DEV`, from `ho_account_commands`.
pub const CMD_ADD_TOYS_DEV: i16 = 20164;
/// The command choosing a vehicle discount: the client's `CMD_HOLIDAY_OPS_SELECT_DISCOUNT`,
/// from `ho_account_commands`. Not supported yet.
pub const CMD_SELECT_DISCOUNT: i16 = 20168;
/// The command buying a marketplace item: the client's
/// `CMD_HOLIDAY_OPS_BUY_MARKETPLACE_ITEM`, from `ho_account_commands`. Not supported yet.
pub const CMD_BUY_MARKETPLACE_ITEM: i16 = 20173;
/// The command buying gift machine coins: the client's
/// `CMD_HOLIDAY_OPS_BUY_GIFT_MACHINE_COINS`, from `ho_account_commands`. Not supported yet.
pub const CMD_BUY_GIFT_MACHINE_COINS: i16 = 20183;
/// The command taking the piggy bank's rewards: the client's
/// `CMD_HOLIDAY_OPS_GET_HO_PIGGY_BANK_REWARDS`, from `ho_account_commands`. Not supported yet.
pub const CMD_GET_PIGGY_BANK_REWARDS: i16 = 20187;
/// The command buying a sack owner level: the client's `CMD_HOLIDAY_OPS_BUY_SACK_LEVEL`, from
/// `ho_account_commands`. Not supported yet.
pub const CMD_BUY_SACK_LEVEL: i16 = 20188;
/// How many bytes the `toyCollection` has, a bit for each toy id: the client's
/// `_TOY_COLLECTION_BYTES_BY_YEAR` of the current year, from `ho_constants`.
const TOY_COLLECTION_BYTES: usize = 27;
/// The bits of a hangar name mask for each of its two ids: the title's, then the
/// description's above it.
const HANGAR_NAME_ID_BITS: u32 = 16;
/// The type of the Holiday Ops Large Boxes, the client's `NewYearLootBoxes.PREMIUM`. It is
/// also the name of their event in the lootbox system, and of their entry point in the
/// hangar.
const LOOTBOX_TYPE: &str = "newYear_premium";
/// The category of the Large Boxes, the one whose texts name them "Large Christmas Box":
/// `common/boxCategory` of the client's `lootbox_newyear_premium` texts.
const LOOTBOX_CATEGORY: &str = "Christmas";
/// The id of the one Large Box the server lists. Our choice.
const LOOTBOX_ID: i64 = 1;
/// How many Large Boxes an account may buy a day, `0` meaning no limit. Our choice.
const LOOTBOX_DAILY_PURCHASE_LIMIT: i64 = 0;
/// The resources the client counts, the `Resource` of its view models, each collected the
/// same amount.
const RESOURCES: [&str; 4] = ["ny_crystal", "ny_emerald", "ny_amber", "ny_iron"];
/// How much of each resource the day's collecting gives: the owner's figure of the live
/// game's daily collecting, which the official guide does not state.
const COLLECTING_AMOUNT: i64 = 200;
/// How much of each resource a collecting gives once days were skipped. Our choice: the
/// same, a skipped day gives nothing extra.
const COLLECTING_SKIPPED_DAYS_AMOUNT: i64 = 200;
/// The `notifyTimeout` of the collecting config, in seconds (a guess at its unit): how long
/// the client waits between its reminders to collect.
const COLLECTING_NOTIFY_TIMEOUT: i64 = 24 * 60 * 60;
/// The collecting's `cooldown` that holds it until the end of the game day, as the client
/// reads it in `getCollectingCooldownTime`.
const COLLECTING_COOLDOWN: &str = "endOfGameDay";


/// What raising a customization object changed: the diff of the account's `holidayOps`, and
/// the `ext` of the answer to the command, which the client's level-up animation reads.
#[derive(Debug)]
pub struct ObjectUpgrade {
    /// The diff of the account's `holidayOps`: the new `objectsLevels`, and the toys the
    /// object's new slots offer.
    diff: Value,
    /// The `ext` of the answer: the object's name, its new level, the toys granted and the
    /// tokens.
    ext: Value,
    /// The diff of the toys granted to slots that are still locked, which count as seen, if
    /// there are any. It is a diff of its own, sent after the first: the client starts its
    /// new toys animation by the unseen flag of the first toy of a diff, so the seen ones
    /// must not come in the first.
    seen_diff: Option<Value>,
    /// Whether the object reached its highest level, and its decoration token was granted,
    /// which the account's `tokens` carry.
    token_granted: bool,
}

impl ObjectUpgrade {

    /// Whether a token was granted, which makes the account's `tokens` part of the diff.
    pub fn token_granted(&self) -> bool {
        self.token_granted
    }

    /// The diff of the account's sync that gives the toys granted to locked slots, to send
    /// after the first, if there are any.
    pub fn seen_diff(&self) -> Option<Vec<(&'static str, Value)>> {
        self.seen_diff.clone().map(|seen_diff| vec![("holidayOps", seen_diff)])
    }

    /// The diff of the account's sync it makes.
    pub fn diff(&self) -> Vec<(&'static str, Value)> {
        vec![("holidayOps", self.diff.clone())]
    }

    /// The `ext` of the answer to the command.
    pub fn ext(&self) -> Value {
        self.ext.clone()
    }

}


/// What the account holds of the event, the `holidayOps` of its sync, by the client's
/// `SyncDataKeys`: the toys the open slots offer and those it hung, no points, and the
/// customization objects at the levels it raised them to. Its hangar name is this mask, or
/// the default one.
pub fn account_data(state: &AccountState, catalog: &ToyCatalog) -> Value {

    let mut data = wgtk::pickle!({
        "slots": (slots_data(state, catalog)),
        "inventoryToys": (inventory_toys(state, catalog)),
        "atmospherePoints": (atmosphere_points(state)),
        "level": (atmosphere_level(state)),
        "objectsLevels": (objects_levels(state)),
        "hangarNameMask": (state.hangar_name_mask().unwrap_or(DEFAULT_HANGAR_NAME_MASK)),
        "resourceCollecting": (resource_collecting_data(state)),
        "toyCollection": (toy_collection_data(state, catalog)),
    });

    if let Some(choice) = state.xp_bonus_choice() {
        if let Value::Dict(entries) = &mut data {
            entries.insert(Value::from("xpBonusChoice"), Value::from(choice));
        }
    }

    data

}

/// Raise the customization object of this name one level, at no price. Nothing is raised,
/// and `None` given, for a name the client does not list or an object at its highest level.
pub fn upgrade_object(state: &mut AccountState, catalog: &ToyCatalog, name: &str) -> io::Result<Option<ObjectUpgrade>> {

    let Some(object) = CustomizationObject::from_name(name) else { return Ok(None) };
    let level = object_level(state, object);
    if level >= OBJECT_MAX_LEVEL {
        return Ok(None);
    }

    let toys_before = offered_toys(state, catalog);
    let open_slots_before = open_slots(state, catalog);
    state.set_object_level(object.id(), level + 1)?;
    let open_slots = open_slots(state, catalog);
    let new_toys = offered_toys(state, catalog)
        .difference(&toys_before)
        .copied()
        .collect::<BTreeSet<_>>();

    // The toys a slot owned while it was locked were never shown: they count as seen once it
    // opens. Those granted now to a locked slot count as seen too, and those granted to an
    // open one are new, even if the account saw them before a reset of its levels.
    let opened_toys = toys_before.iter()
        .filter(|(slot_id, _)| open_slots.contains(slot_id) && !open_slots_before.contains(slot_id))
        .copied()
        .collect::<BTreeSet<_>>();
    let open_new_toys = new_toys.iter()
        .filter(|(slot_id, _)| open_slots.contains(slot_id))
        .copied()
        .collect::<BTreeSet<_>>();
    let locked_new_toys = new_toys.difference(&open_new_toys)
        .copied()
        .collect::<BTreeSet<_>>();
    state.set_toys_seen(&opened_toys, true)?;
    state.set_toys_seen(&locked_new_toys, true)?;
    state.set_toys_seen(&open_new_toys, false)?;

    let diff = wgtk::pickle!({
        "objectsLevels": (objects_levels(state)),
        "atmospherePoints": (atmosphere_points(state)),
        "level": (atmosphere_level(state)),
        "inventoryToys": (toys_data(state, &open_new_toys, &open_slots)),
    });
    let seen_diff = (!locked_new_toys.is_empty())
        .then(|| wgtk::pickle!({"inventoryToys": (toys_data(state, &locked_new_toys, &open_slots))}));

    // The highest level gives the object's decoration token, which the client's max level
    // reward needs in the answer, and which the account's tokens carry (see `standing_tokens`).
    let decoration_token = (level + 1 >= OBJECT_MAX_LEVEL).then(|| object.decoration_token());

    let tokens = Value::List(decoration_token.into_iter().map(Value::from).collect());
    let ext = wgtk::pickle!({
        "objectName": (object.name()),
        "level": (level + 1),
        "ho27Toys": (granted_toys_data(&new_toys)),
        "tokens": (tokens),
    });

    Ok(Some(ObjectUpgrade { diff, ext, seen_diff, token_granted: decoration_token.is_some() }))

}

/// The tokens the account always holds, which follow its state rather than being granted
/// once: the one that shows the edit button of its hangar name, and the decoration token of
/// each customization object at its highest level.
pub fn standing_tokens(state: &AccountState) -> Vec<&'static str> {

    let decoration_tokens = CustomizationObject::ALL.into_iter()
        .filter(|&object| object_level(state, object) >= OBJECT_MAX_LEVEL)
        .map(CustomizationObject::decoration_token);

    std::iter::once(HANGAR_NAME_REROLL_TOKEN)
        .chain(decoration_tokens)
        .collect()

}

/// Hang the toy of this id in the slot of this id, or empty the slot with a toy id of
/// `-1`, and give what changed of the account's `holidayOps`: the toy of that slot. Nothing
/// is hung, and `None` given, for a slot that is not open or a toy it is not offered.
pub fn hang_toy(state: &mut AccountState, catalog: &ToyCatalog, slot_id: i64, toy_id: i64) -> io::Result<Option<Value>> {

    let offers = catalog.offers(|object| object_level(state, object), OBJECT_MAX_LEVEL);
    let open_offer = offers.iter().find(|offer| offer.slot_def().id() == slot_id && offer.is_open());
    let offered = open_offer
        .is_some_and(|offer| offer.toy_defs().iter().any(|toy_def| toy_def.id() == toy_id));

    if toy_id == DEFAULT_TOY && open_offer.is_some() {
        state.set_hung_toy(slot_id, None)?;
    } else if offered {
        state.set_hung_toy(slot_id, Some(toy_id))?;
    } else {
        return Ok(None);
    }

    // The client merges a dict into its list of slots by index, and reads the slots'
    // diff as a dict.
    let slots = Value::Dict(BTreeMap::from([(Value::from(slot_id), Value::from(toy_id))]));

    Ok(Some(wgtk::pickle!({"slots": (slots)})))

}

/// Mark the toys of this slot as seen, as the client asks when it shows them, and give what
/// changed of the account's `holidayOps`: those toys. `None` is given for a slot with none.
pub fn see_toys(state: &mut AccountState, catalog: &ToyCatalog, slot_id: i64) -> io::Result<Option<Value>> {

    let toys = offered_toys(state, catalog)
        .into_iter()
        .filter(|&(toy_slot_id, _)| toy_slot_id == slot_id)
        .collect::<BTreeSet<_>>();

    if toys.is_empty() {
        return Ok(None);
    }

    state.set_toys_seen(&toys, true)?;

    Ok(Some(wgtk::pickle!({"inventoryToys": (toys_data(state, &toys, &open_slots(state, catalog)))})))

}

/// Collect the day's Holiday Ops resources, at this time in seconds since the epoch, and
/// give the amount of each. Nothing is collected, and `None` given, once the day's
/// resources were collected; the amount is the larger one once days were skipped, as the
/// client counts them from the day the event started.
pub fn collect_resources(state: &mut AccountState, event_start: i64, now: i64) -> io::Result<Option<Vec<(String, i64)>>> {

    let day = (now - GAME_DAY_START) / SECONDS_IN_DAY;
    let last_day = state.resource_collecting()
        .map_or((event_start - GAME_DAY_START) / SECONDS_IN_DAY - 1, |(last_day, _)| last_day);
    if day <= last_day {
        return Ok(None);
    }

    let skipped_days = day - last_day - 1;
    let amount = if skipped_days > 0 { COLLECTING_SKIPPED_DAYS_AMOUNT } else { COLLECTING_AMOUNT };
    let amounts = RESOURCES.into_iter()
        .map(|resource| (resource.to_string(), amount))
        .collect::<Vec<_>>();

    state.add_currencies(amounts.iter().cloned(), (day, now))?;

    Ok(Some(amounts))

}

/// Convert this amount of the resource at the first index into the resource at the second, at
/// the rate of `RESOURCE_CONVERTER_COEFFICIENTS`, as the client's converter does: it gets the
/// amount over the first coefficient, times the second, the rest being lost. Refused if
/// an index or the amount is invalid, nothing would be received, or the account has too little.
pub fn convert_resources(state: &mut AccountState, from_index: i64, to_index: i64, amount: i64) -> io::Result<Result<(), Refusal>> {

    let Some(from_resource) = resource_by_index(from_index) else {
        return Ok(Err(Refusal::WrongArgs("Invalid resource id")));
    };
    let Some(to_resource) = resource_by_index(to_index) else {
        return Ok(Err(Refusal::WrongArgs("Invalid resource id")));
    };

    let received = amount / RESOURCE_CONVERTER_COEFFICIENTS[0] * RESOURCE_CONVERTER_COEFFICIENTS[1];
    if from_index == to_index || amount <= 0 || received <= 0 {
        return Ok(Err(Refusal::WrongArgs("Invalid amount count")));
    }

    if state.currency(from_resource) < amount {
        return Ok(Err(Refusal::Failure("Insufficient amount")));
    }

    state.exchange_currencies((from_resource, amount), (to_resource, received))?;

    Ok(Ok(()))

}

/// Give the account this amount of the resource at this index: the developer command of the
/// client. Refused if the index or the amount is invalid.
pub fn add_resources(state: &mut AccountState, amount: i64, index: i64) -> io::Result<Result<(), Refusal>> {

    let Some(resource) = resource_by_index(index) else {
        return Ok(Err(Refusal::WrongArgs("Invalid resource id")));
    };

    if amount <= 0 {
        return Ok(Err(Refusal::WrongArgs("Invalid amount count")));
    }

    state.add_currency(resource, amount)?;

    Ok(Ok(()))

}

/// Keep the experience bonus the account chose, by its id, and give what changed of the
/// account's `holidayOps`: that choice. `None` is given for a negative id. The client only
/// offers the ids of its `battle_bonuses_config`, which we do not send, so no id is checked
/// against it.
pub fn choose_xp_bonus(state: &mut AccountState, choice: i64) -> io::Result<Option<Value>> {

    if choice < 0 {
        return Ok(None);
    }

    state.set_xp_bonus_choice(choice)?;

    Ok(Some(wgtk::pickle!({"xpBonusChoice": choice})))

}

/// The `resourceCollecting` of the account: the game day it last collected on, the time it
/// did, and a count the client does not use, none of them before it collects.
pub fn resource_collecting_data(state: &AccountState) -> Value {
    match state.resource_collecting() {
        Some((day, time)) => wgtk::pickle!(((day), (time), 0)),
        None => wgtk::pickle!((None, None, None)),
    }
}

/// The name of the resource at this index, in the order the client counts them
/// (`HOCurrency.ALL`), if there is one.
fn resource_by_index(index: i64) -> Option<&'static str> {
    usize::try_from(index).ok().and_then(|index| RESOURCES.get(index).copied())
}

/// The `toyCollection` of the account, as the client indexes it: a list of bytes, with a bit
/// for each toy id (`getToyMask`: byte `id / 8`, bit `id % 8`), set for the toys the account
/// owns for any slot.
fn toy_collection_data(state: &AccountState, catalog: &ToyCatalog) -> Value {

    let mut collection = vec![0i64; TOY_COLLECTION_BYTES];

    for (_, toy_id) in offered_toys(state, catalog) {
        let byte = usize::try_from(toy_id / 8).ok().and_then(|byte| collection.get_mut(byte));
        if let Some(byte) = byte {
            *byte |= 1 << (toy_id % 8);
        }
    }

    Value::List(collection.into_iter().map(Value::from).collect())

}

/// The `slots` of the account: the toy hung in each slot, by the slot's id, `-1` for none.
/// A toy the account no longer owns for its slot, which the client would not find among its
/// toys, counts as none.
fn slots_data(state: &AccountState, catalog: &ToyCatalog) -> Value {

    let owned_toys = offered_toys(state, catalog);

    Value::List((0..SLOTS as i64)
        .map(|slot_id| state.hung_toy(slot_id)
            .filter(|&toy_id| owned_toys.contains(&(slot_id, toy_id)))
            .unwrap_or(DEFAULT_TOY))
        .map(Value::from)
        .collect())

}

/// The `inventoryToys` of the account: for each slot that has toys, by its id, the toys the
/// account owns for it by id, each with its count of one, its unseen flag (new if its slot is
/// open and the account did not see it), and the number of slots it is hung in.
fn inventory_toys(state: &AccountState, catalog: &ToyCatalog) -> Value {
    toys_data(state, &offered_toys(state, catalog), &open_slots(state, catalog))
}

/// The toys the account owns, for every slot, as `(slot id, toy id)`.
fn offered_toys(state: &AccountState, catalog: &ToyCatalog) -> BTreeSet<(i64, i64)> {

    let offers = catalog.offers(|object| object_level(state, object), OBJECT_MAX_LEVEL);

    offers.iter()
        .flat_map(|offer| offer.toy_defs().iter().map(|toy_def| (offer.slot_def().id(), toy_def.id())))
        .collect()

}

/// The ids of the slots that are open, their object being at their level.
fn open_slots(state: &AccountState, catalog: &ToyCatalog) -> BTreeSet<i64> {

    let offers = catalog.offers(|object| object_level(state, object), OBJECT_MAX_LEVEL);

    offers.iter()
        .filter(|offer| offer.is_open())
        .map(|offer| offer.slot_def().id())
        .collect()

}

/// These toys, as `(slot id, toy id)`, in the shape of `inventoryToys`: by slot id then toy
/// id, each with its count of one, its unseen flag and the number of slots it is hung in. A
/// toy is new if its slot is open (these slot ids) and the account did not see it: the toys of
/// a locked slot are never shown, so they count as seen.
fn toys_data(state: &AccountState, toys: &BTreeSet<(i64, i64)>, open_slots: &BTreeSet<i64>) -> Value {

    let mut slots = BTreeMap::<Value, BTreeMap<Value, Value>>::new();

    for &(slot_id, toy_id) in toys {
        let hung = i64::from(state.hung_toy(slot_id) == Some(toy_id));
        let seen = state.is_toy_seen(slot_id, toy_id) || !open_slots.contains(&slot_id);
        let unseen_flag = if seen { TOY_SEEN } else { TOY_NEW };
        slots.entry(Value::from(slot_id)).or_default()
            .insert(Value::from(toy_id), wgtk::pickle!((1, (unseen_flag), (hung))));
    }

    Value::Dict(slots.into_iter()
        .map(|(slot_id, toys)| (slot_id, Value::Dict(toys)))
        .collect())

}

/// These toys, as `(slot id, toy id)`, in the shape the client reads of what an upgrade
/// granted: a count of one for each, by toy id, grouped by slot id. Only the sum of the
/// counts is read, so the group key is our choice.
fn granted_toys_data(toys: &BTreeSet<(i64, i64)>) -> Value {

    let mut slots = BTreeMap::<Value, BTreeMap<Value, Value>>::new();

    for &(slot_id, toy_id) in toys {
        slots.entry(Value::from(slot_id)).or_default().insert(Value::from(toy_id), Value::from(1));
    }

    Value::Dict(slots.into_iter()
        .map(|(slot_id, toys)| (slot_id, Value::Dict(toys)))
        .collect())

}

/// The `atmospherePoints` of the account: the points of every level each customization
/// object reached.
fn atmosphere_points(state: &AccountState) -> i64 {
    CustomizationObject::ALL.into_iter()
        .map(|object| OBJECT_LEVEL_POINTS[..=object_level(state, object) as usize].iter().sum::<i64>())
        .sum()
}

/// The atmosphere level of the account, from 1: how many of the levels' limits its points
/// reach. The client computes the level it shows from the points itself, so this `level` is
/// only what it reads as the highest level reached (a guess at its meaning, from
/// `LevelInfo.isAchieved`).
fn atmosphere_level(state: &AccountState) -> i64 {
    let points = atmosphere_points(state);
    ATMOSPHERE_LEVEL_LIMITS.iter().filter(|&&limit| limit <= points).count() as i64
}

/// The `objectsLevels` of the account: the level of each customization object, by id.
fn objects_levels(state: &AccountState) -> Value {
    Value::Dict(CustomizationObject::ALL.into_iter()
        .map(|object| (Value::from(object.id()), Value::from(object_level(state, object))))
        .collect::<BTreeMap<_, _>>())
}

/// The level the account's customization object is at.
fn object_level(state: &AccountState, object: CustomizationObject) -> i64 {
    state.object_level(object.id()).unwrap_or(OBJECT_START_LEVEL)
}

/// Whether this is the mask of a hangar name the client lists: a title and a description,
/// each from 1 to the number of choices, and nothing above them.
pub fn is_hangar_name_mask_valid(mask: i64) -> bool {

    let id_mask = (1 << HANGAR_NAME_ID_BITS) - 1;
    let title = mask & id_mask;
    let description = (mask >> HANGAR_NAME_ID_BITS) & id_mask;
    let choices = 1..=HANGAR_NAME_CHOICES;

    mask >= 0 && mask >> (2 * HANGAR_NAME_ID_BITS) == 0 && choices.contains(&title) && choices.contains(&description)

}

/// The event's configs, the `ho_config` of the server settings, with this window of
/// time, in seconds since the epoch.
pub fn config(window: (i64, i64)) -> Value {

    let level_limits = Value::List(ATMOSPHERE_LEVEL_LIMITS.into_iter().map(Value::from).collect());
    let converter_coefficients = Value::List(RESOURCE_CONVERTER_COEFFICIENTS.into_iter().map(Value::from).collect());

    // Each customization object, by its name, is given its levels, whose first is the one
    // it starts at, as the client indexes them by level.
    let objects = Value::Dict(CustomizationObject::ALL.into_iter()
        .map(|object| (Value::from(object.name()), object_levels(object)))
        .collect::<BTreeMap<_, _>>());

    wgtk::pickle!({
        "general_config": {
            "atmosphereLevelLimits": (level_limits),
            "resourceConverterCoefficients": (converter_coefficients),
            "hangarNameRerollToken": HANGAR_NAME_REROLL_TOKEN,
            "hangarNameSetToken": HANGAR_NAME_SET_TOKEN,
            "eventStartTime": (window.0),
            "eventEndTime": (window.1),
            "tokenExpiryTime": 0,
            "friendServiceEnabled": false,
            "friendServiceRequestDelay": 0,
            "maxNameTitleID": HANGAR_NAME_CHOICES,
            "maxNameDescriptionID": HANGAR_NAME_CHOICES,
            "surpriseToken": "ho27:surprise",
        },
        "objects_config": (objects),
        "resource_collecting_config": {
            "friendResources": {},
            "collectings": (Value::List(vec![resource_collecting()])),
            "notifyTimeout": COLLECTING_NOTIFY_TIMEOUT,
        },
        "celebrity_config": {"questCount": 0},
    })

}

/// The server settings that show the Large Boxes entry point in the hangar, with this
/// window of time, in seconds since the epoch: the global switch of the lootbox system
/// (`isLootBoxesEnabled`), its events (`lootbox_system_config`) and the boxes it lists
/// (`lootBoxes_config`). The client's lootbox controller only shows the entry point of
/// its main event once it is active and has an enabled box of its type, and counts the
/// account's boxes from their tokens, so the entry reads 0 while there are none.
pub fn lootbox_settings(window: (i64, i64)) -> [(Value, Value); 3] {

    let boxes_priority = Value::Tuple(vec![Value::from(LOOTBOX_CATEGORY)]);

    let system_config = wgtk::pickle!({
        "mainEntryPoint": LOOTBOX_TYPE,
        "events": {
            LOOTBOX_TYPE: {
                "enabled": true,
                "boxesPriority": (boxes_priority),
                "start": (window.0),
                "finish": (window.1),
                "dailyPurchaseLimit": LOOTBOX_DAILY_PURCHASE_LIMIT,
            },
        },
    });

    let boxes_config = wgtk::pickle!({
        LOOTBOX_ID: {
            "enabled": true,
            "type": LOOTBOX_TYPE,
            "category": LOOTBOX_CATEGORY,
            "bonus": {},
            "statsInfo": "",
            "historyName": LOOTBOX_TYPE,
            "limits": {},
        },
    });

    [
        (Value::from("isLootBoxesEnabled"), Value::Bool(true)),
        (Value::from("lootbox_system_config"), system_config),
        (Value::from("lootBoxes_config"), boxes_config),
    ]

}

/// The one resource collecting the event offers, with its `id`, the `resourcesCollecting`
/// for the day's collecting and for one after skipped days (the client picks by the number
/// of days skipped, the last for any more), and its `cooldown`.
fn resource_collecting() -> Value {

    wgtk::pickle!({
        "id": 0,
        "resourcesCollecting": (Value::List(vec![
            collecting_resources(COLLECTING_AMOUNT),
            collecting_resources(COLLECTING_SKIPPED_DAYS_AMOUNT),
        ])),
        "cooldown": COLLECTING_COOLDOWN,
    })

}

/// What a collecting gives: this amount of each resource.
fn collecting_resources(amount: i64) -> Value {

    Value::Dict(RESOURCES.into_iter()
        .map(|resource| (Value::from(resource), Value::from(amount)))
        .collect::<BTreeMap<_, _>>())

}

/// The levels of a customization object, each with its `id`, its `price` (none), the
/// atmosphere `points` it gives and the `token` marking it reached.
fn object_levels(object: CustomizationObject) -> Value {

    Value::List((0..OBJECT_LEVELS).map(|level| {
        let token = format!("ho27:object{}:level{level}", object.name());
        wgtk::pickle!({
            "id": level,
            "price": {},
            "points": (OBJECT_LEVEL_POINTS[level as usize]),
            "token": (token.as_str()),
        })
    }).collect())

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn objects_are_keyed_as_the_client_reads_them() {

        let Value::Dict(config) = config((0, 1)) else { panic!("The config is not a dict") };
        let Some(Value::Dict(objects)) = config.get(&Value::from("objects_config")) else { panic!("No objects config") };
        let Value::Dict(account) = account_data(&AccountState::default(), &ToyCatalog::default()) else { panic!("The account data is not a dict") };
        let Some(Value::Dict(levels)) = account.get(&Value::from("objectsLevels")) else { panic!("No object levels") };

        // The config goes by the objects' names, and the account's levels by their ids.
        for object in CustomizationObject::ALL {
            assert!(objects.contains_key(&Value::from(object.name())));
            assert!(levels.contains_key(&Value::from(object.id())));
        }

        assert_eq!(objects.len(), CustomizationObject::ALL.len());
        assert_eq!(levels.len(), CustomizationObject::ALL.len());

    }

    #[test]
    fn lootbox_entry_point_has_an_enabled_box_of_its_type() {

        let settings = lootbox_settings((10, 20)).into_iter().collect::<BTreeMap<_, _>>();
        let Some(Value::Dict(system)) = settings.get(&Value::from("lootbox_system_config")) else { panic!("No system config") };
        let Some(Value::Dict(boxes)) = settings.get(&Value::from("lootBoxes_config")) else { panic!("No boxes config") };

        // The main entry point is an event of the config, and a listed box is enabled and of its type.
        let Some(Value::Dict(events)) = system.get(&Value::from("events")) else { panic!("No events") };
        assert_eq!(system.get(&Value::from("mainEntryPoint")), Some(&Value::from(LOOTBOX_TYPE)));
        assert!(events.contains_key(&Value::from(LOOTBOX_TYPE)));

        let Some(Value::Dict(lootbox)) = boxes.get(&Value::from(LOOTBOX_ID)) else { panic!("No box") };
        assert_eq!(lootbox.get(&Value::from("enabled")), Some(&Value::Bool(true)));
        assert_eq!(lootbox.get(&Value::from("type")), Some(&Value::from(LOOTBOX_TYPE)));

    }

    #[test]
    fn objects_are_upgraded_up_to_their_highest_level() {

        let mut state = AccountState::default();
        let catalog = ToyCatalog::default();
        let tree = CustomizationObject::Tree;

        assert!(upgrade_object(&mut state, &catalog, "Unknown").unwrap().is_none());

        for level in OBJECT_START_LEVEL..OBJECT_MAX_LEVEL {
            assert_eq!(object_level(&state, tree), level);
            assert!(upgrade_object(&mut state, &catalog, "Fir").unwrap().is_some());
        }

        // The tree is at its highest level now, and the other objects were not raised.
        assert_eq!(object_level(&state, tree), OBJECT_MAX_LEVEL);
        assert!(upgrade_object(&mut state, &catalog, "Fir").unwrap().is_none());
        assert_eq!(object_level(&state, CustomizationObject::Fair), OBJECT_START_LEVEL);

    }

    #[test]
    fn atmosphere_follows_the_levels_of_the_objects() {

        let mut state = AccountState::default();
        let catalog = ToyCatalog::default();

        // A new account has the first level of each object done: 3 times 5 points, the
        // second atmosphere level.
        assert_eq!(atmosphere_points(&state), 15);
        assert_eq!(atmosphere_level(&state), 2);

        // The tree's next upgrades give 5, 10 and 10 points: 40 points, the fifth level.
        for _ in 0..3 {
            upgrade_object(&mut state, &catalog, "Fir").unwrap();
        }
        assert_eq!(atmosphere_points(&state), 40);
        assert_eq!(atmosphere_level(&state), 5);

        // Every object at its highest level is the whole 150 points, the tenth level.
        for name in ["Fir", "Fair", "Installation"] {
            while upgrade_object(&mut state, &catalog, name).unwrap().is_some() {}
        }
        assert_eq!(atmosphere_points(&state), 150);
        assert_eq!(atmosphere_level(&state), 10);

    }

    #[test]
    fn the_highest_level_gives_the_decoration_token() {

        let mut state = AccountState::default();
        let catalog = ToyCatalog::default();

        // Only the last upgrade of the tree gives its token, and the other objects get none.
        for _ in OBJECT_START_LEVEL..OBJECT_MAX_LEVEL - 1 {
            assert!(!upgrade_object(&mut state, &catalog, "Fir").unwrap().unwrap().token_granted());
        }
        assert!(!standing_tokens(&state).contains(&"ho:deco:fir"));

        let last = upgrade_object(&mut state, &catalog, "Fir").unwrap().unwrap();
        assert!(last.token_granted());
        assert!(last.ext().to_string().contains("ho:deco:fir"));
        assert!(standing_tokens(&state).contains(&"ho:deco:fir"));
        assert!(!standing_tokens(&state).contains(&"ho:deco:fair"));
        assert!(standing_tokens(&state).contains(&HANGAR_NAME_REROLL_TOKEN));

    }

    #[test]
    fn toys_are_new_until_their_slot_is_seen() {

        let mut state = AccountState::default();
        let toys = BTreeSet::from([(3, 7)]);
        let open_slots = BTreeSet::from([3]);

        // A toy nobody saw is new: one unseen, none hung.
        assert_eq!(toys_data(&state, &toys, &open_slots).to_string(), "{3: {7: (1, 2, 0)}}");

        state.set_toys_seen(&toys, true).unwrap();
        assert_eq!(toys_data(&state, &toys, &open_slots).to_string(), "{3: {7: (1, 0, 0)}}");

        // Granted again, it is new again.
        state.set_toys_seen(&toys, false).unwrap();
        assert_eq!(toys_data(&state, &toys, &open_slots).to_string(), "{3: {7: (1, 2, 0)}}");

        // The toys of a locked slot are never shown, so they count as seen.
        assert_eq!(toys_data(&state, &toys, &BTreeSet::new()).to_string(), "{3: {7: (1, 0, 0)}}");

    }

    #[test]
    fn an_upgrade_marks_only_the_toys_of_open_slots_as_new() {

        let mut state = AccountState::default();
        let catalog = ToyCatalog::sample();

        // At the start level (1) the ball slots are locked: their two toys each count as seen.
        assert_eq!(
            inventory_toys(&state, &catalog).to_string(),
            "{1: {1: (1, 0, 0), 2: (1, 0, 0)}, 2: {1: (1, 0, 0), 2: (1, 0, 0)}}",
        );

        // Level 2 opens the first ball slot, and grants two toys to both: those of the open
        // slot are new, in a diff of their own, and those of the locked one come after, seen.
        let upgrade = upgrade_object(&mut state, &catalog, "Fir").unwrap().unwrap();
        assert!(upgrade.diff()[0].1.to_string().contains("'inventoryToys': {1: {3: (1, 2, 0), 4: (1, 2, 0)}}"));
        assert_eq!(
            upgrade.seen_diff().unwrap()[0].1.to_string(),
            "{'inventoryToys': {2: {3: (1, 0, 0), 4: (1, 0, 0)}}}",
        );

        // The toys the slot owned before it opened were seen already: nothing but the two
        // new ones is marked, now or after a new login.
        assert_eq!(
            inventory_toys(&state, &catalog).to_string(),
            "{1: {1: (1, 0, 0), 2: (1, 0, 0), 3: (1, 2, 0), 4: (1, 2, 0)}, \
             2: {1: (1, 0, 0), 2: (1, 0, 0), 3: (1, 0, 0), 4: (1, 0, 0)}}",
        );

        // Seeing the slot's toys clears their marks.
        see_toys(&mut state, &catalog, 1).unwrap();
        assert!(inventory_toys(&state, &catalog).to_string().starts_with("{1: {1: (1, 0, 0), 2: (1, 0, 0), 3: (1, 0, 0), 4: (1, 0, 0)}"));

    }

    #[test]
    fn resources_are_collected_once_a_game_day() {

        let mut state = AccountState::default();
        let event_start = 100 * SECONDS_IN_DAY + GAME_DAY_START;

        // The event started a game day ago: more resources for the day that was skipped.
        let now = event_start + SECONDS_IN_DAY;
        let amounts = collect_resources(&mut state, event_start, now).unwrap().unwrap();
        assert_eq!(amounts.len(), RESOURCES.len());
        assert!(amounts.iter().all(|(_, amount)| *amount == COLLECTING_SKIPPED_DAYS_AMOUNT));

        // Nothing more the same day, and the base amount the day after.
        assert!(collect_resources(&mut state, event_start, now + 60).unwrap().is_none());
        let amounts = collect_resources(&mut state, event_start, now + SECONDS_IN_DAY).unwrap().unwrap();
        assert!(amounts.iter().all(|(_, amount)| *amount == COLLECTING_AMOUNT));

    }

    #[test]
    fn hangar_name_masks_are_checked() {

        // The default name and the last of the lists are valid, the description over the
        // title.
        assert!(is_hangar_name_mask_valid(DEFAULT_HANGAR_NAME_MASK));
        assert!(is_hangar_name_mask_valid((HANGAR_NAME_CHOICES << HANGAR_NAME_ID_BITS) | HANGAR_NAME_CHOICES));

        // Ids out of the lists, a negative mask and bits above the two ids are not.
        assert!(!is_hangar_name_mask_valid(0));
        assert!(!is_hangar_name_mask_valid(1 << HANGAR_NAME_ID_BITS));
        assert!(!is_hangar_name_mask_valid((1 << HANGAR_NAME_ID_BITS) | (HANGAR_NAME_CHOICES + 1)));
        assert!(!is_hangar_name_mask_valid(-1));
        assert!(!is_hangar_name_mask_valid((1 << (2 * HANGAR_NAME_ID_BITS)) | DEFAULT_HANGAR_NAME_MASK));

    }

    #[test]
    fn converting_resources_follows_the_client_rate_and_checks_the_balance() {

        let mut state = AccountState::default();
        state.add_currency("ny_crystal", 200).unwrap();

        // 100 over 50, times 40: 80 received for 100 given; what is not a multiple is lost.
        assert_eq!(convert_resources(&mut state, 0, 1, 125).unwrap(), Ok(()));
        assert_eq!(state.currency("ny_crystal"), 75);
        assert_eq!(state.currency("ny_emerald"), 80);

        // More than the balance, the same resource, an unknown one, a negative amount and
        // one too small to receive anything are all refused, and change nothing.
        assert_eq!(convert_resources(&mut state, 0, 1, 100).unwrap(), Err(Refusal::Failure("Insufficient amount")));
        assert!(matches!(convert_resources(&mut state, 0, 0, 50).unwrap(), Err(Refusal::WrongArgs(_))));
        assert!(matches!(convert_resources(&mut state, 0, 4, 50).unwrap(), Err(Refusal::WrongArgs(_))));
        assert!(matches!(convert_resources(&mut state, -1, 1, 50).unwrap(), Err(Refusal::WrongArgs(_))));
        assert!(matches!(convert_resources(&mut state, 0, 1, -50).unwrap(), Err(Refusal::WrongArgs(_))));
        assert!(matches!(convert_resources(&mut state, 0, 1, 49).unwrap(), Err(Refusal::WrongArgs(_))));
        assert_eq!(state.currency("ny_crystal"), 75);
        assert_eq!(state.currency("ny_emerald"), 80);

    }

    #[test]
    fn the_developer_command_adds_resources_by_index() {

        let mut state = AccountState::default();

        assert_eq!(add_resources(&mut state, 30, 3).unwrap(), Ok(()));
        assert_eq!(state.currency("ny_iron"), 30);

        assert!(matches!(add_resources(&mut state, 30, 4).unwrap(), Err(Refusal::WrongArgs(_))));
        assert!(matches!(add_resources(&mut state, 0, 3).unwrap(), Err(Refusal::WrongArgs(_))));

    }

    #[test]
    fn the_chosen_experience_bonus_is_kept_and_synced() {

        let mut state = AccountState::default();
        let catalog = ToyCatalog::sample();

        let Value::Dict(account) = account_data(&state, &catalog) else { panic!("The account data is not a dict") };
        assert!(!account.contains_key(&Value::from("xpBonusChoice")));

        assert_eq!(choose_xp_bonus(&mut state, 1).unwrap().unwrap().to_string(), "{'xpBonusChoice': 1}");
        assert!(choose_xp_bonus(&mut state, -1).unwrap().is_none());

        let Value::Dict(account) = account_data(&state, &catalog) else { panic!("The account data is not a dict") };
        assert_eq!(account.get(&Value::from("xpBonusChoice")), Some(&Value::from(1)));

    }

    #[test]
    fn the_toy_collection_has_a_bit_for_each_owned_toy() {

        let state = AccountState::default();
        let catalog = ToyCatalog::sample();

        // The sample's first two balls (ids 1 and 2) are owned at the start level.
        let Value::List(collection) = toy_collection_data(&state, &catalog) else { panic!("The collection is not a list") };
        assert_eq!(collection.len(), TOY_COLLECTION_BYTES);
        assert_eq!(collection[0], Value::from(0b110));
        assert!(collection[1..].iter().all(|byte| *byte == Value::from(0)));

    }

}
