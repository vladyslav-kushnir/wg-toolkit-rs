//! What the account keeps from one session to the next: its balances (credits, gold and
//! free experience), the experience of its vehicles, what it researched and the vehicles
//! it bought, its item stock, vehicle loadouts and customization. They are written
//! to a JSON file when one is given, so they survive server restarts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::io::Write;
use std::{fs, io};

use serde_json::{json, Value as Json};

use wgtk::pickle::Value;

use crate::game::season_type::SeasonType;

use super::vehicle_setups::VehicleSetups;
use super::refusal::Refusal;


/// The credits of an account whose state doesn't say. Our choice.
const NEW_CREDITS: i64 = 100_000_000;

/// The gold of an account whose state doesn't say. Our choice.
const NEW_GOLD: i64 = 1_000_000;

/// The free experience of an account whose state doesn't say. Our choice.
const NEW_FREE_XP: i64 = 1_000_000;


/// The account's kept state, see the module's documentation.
#[derive(Debug, Clone)]
pub struct AccountState {
    /// The file it is kept in, if any.
    path: Option<PathBuf>,
    /// How many credits the account has.
    credits: i64,
    /// How much gold the account has.
    gold: i64,
    /// How much free experience the account has.
    free_xp: i64,
    /// The experience each vehicle earned, by the vehicle's integer descriptor, which
    /// researching its next items spends before free experience.
    vehicle_xp: BTreeMap<i64, i64>,
    /// The items the account researched, by integer descriptor: the vehicles and modules
    /// it unlocked beyond those every account starts with.
    researched: BTreeSet<i64>,
    /// The vehicles the account bought, as `<nation>:<name>`, in the order it bought them.
    bought_vehicles: Vec<String>,
    /// How many of each item the account owns outside its vehicles, by integer descriptor:
    /// shells, optional devices and equipment. An item it has none of is absent.
    item_stock: BTreeMap<i64, i64>,
    /// The loadouts and settings of the vehicles that changed from their defaults, by the
    /// vehicle's qualified name.
    vehicle_setups: BTreeMap<String, VehicleSetups>,
    /// How many of each customization item the account owns outside its vehicles' outfits, by
    /// the item's integer descriptor, then by the key of the vehicle it is bound to: its type's
    /// integer descriptor, or 0 for the items bound to none (`UNBOUND_VEH_KEY`). Counts above
    /// zero only.
    customization_items: BTreeMap<i64, BTreeMap<i64, i64>>,
    /// The outfit each vehicle wears in each season, by the vehicle's type integer
    /// descriptor, as the bytes the client sent. A season without one is absent.
    outfits: BTreeMap<i64, BTreeMap<SeasonType, Vec<u8>>>,
}

impl Default for AccountState {

    /// The state of a new account: the starting balances, and nothing else.
    fn default() -> Self {
        Self {
            path: None,
            credits: NEW_CREDITS,
            gold: NEW_GOLD,
            free_xp: NEW_FREE_XP,
            vehicle_xp: BTreeMap::new(),
            researched: BTreeSet::new(),
            bought_vehicles: Vec::new(),
            item_stock: BTreeMap::new(),
            vehicle_setups: BTreeMap::new(),
            customization_items: BTreeMap::new(),
            outfits: BTreeMap::new(),
        }
    }

}

impl AccountState {

    /// The state kept in this file, a new account's if it does not exist yet, or without
    /// a file.
    pub fn load(path: Option<&Path>) -> io::Result<Self> {

        let mut state = Self { path: path.map(Path::to_path_buf), ..Self::default() };
        let Some(path) = path.filter(|path| path.exists()) else { return Ok(state) };

        let json = serde_json::from_slice::<Json>(&fs::read(path)?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("Failed to parse {path:?}: {e}")))?;

        state.credits = json["credits"].as_i64().unwrap_or(state.credits);
        state.gold = json["gold"].as_i64().unwrap_or(state.gold);
        state.free_xp = json["free_xp"].as_i64().unwrap_or(state.free_xp);

        for (key, xp) in json["vehicle_xp"].as_object().into_iter().flatten() {
            if let (Ok(key), Some(xp)) = (key.parse(), xp.as_i64()) {
                state.vehicle_xp.insert(key, xp);
            }
        }

        state.researched.extend(json["researched"].as_array().into_iter().flatten().filter_map(Json::as_i64));
        state.bought_vehicles.extend(json["bought_vehicles"].as_array().into_iter().flatten()
            .filter_map(Json::as_str)
            .map(str::to_string));

        for (key, count) in json["item_stock"].as_object().into_iter().flatten() {
            if let (Ok(key), Some(count)) = (key.parse(), count.as_i64().filter(|count| *count > 0)) {
                state.item_stock.insert(key, count);
            }
        }

        let shared_loadout_stock = json["shared_loadout_stock"].as_bool().unwrap_or(false);
        for (name, setups) in json["vehicle_setups"].as_object().into_iter().flatten() {
            if let Some(setups) = VehicleSetups::from_json(setups) {
                if !shared_loadout_stock {
                    for (item, count) in setups.legacy_surplus() {
                        let stock = state.item_stock.entry(item).or_default();
                        *stock = stock.saturating_add(count);
                    }
                }
                state.vehicle_setups.insert(name.clone(), setups);
            }
        }

        state.read_styling(&json);

        Ok(state)

    }

    /// Read the customization items and the outfits of a state file, if it has some: the
    /// entries that are not as it writes them are left out.
    fn read_styling(&mut self, json: &Json) {

        for (item, counts) in json["customization_items"].as_object().into_iter().flatten() {

            let Ok(item) = item.parse::<i64>() else { continue };

            for (vehicle, count) in counts.as_object().into_iter().flatten() {
                if let (Ok(vehicle), Some(count)) = (vehicle.parse::<i64>(), count.as_i64().filter(|count| *count > 0)) {
                    self.customization_items.entry(item).or_default().insert(vehicle, count);
                }
            }

        }

        for (vehicle, seasons) in json["outfits"].as_object().into_iter().flatten() {

            let Ok(vehicle) = vehicle.parse::<i64>() else { continue };

            for (season, outfit) in seasons.as_object().into_iter().flatten() {

                let season = season.parse::<i64>().ok().and_then(SeasonType::from_wire);
                let outfit = outfit.as_str().and_then(from_hex).filter(|outfit| !outfit.is_empty());

                if let (Some(season), Some(outfit)) = (season, outfit) {
                    self.outfits.entry(vehicle).or_default().insert(season, outfit);
                }

            }

        }

    }

    /// How many credits the account has.
    pub fn credits(&self) -> i64 {
        self.credits
    }

    /// How much gold the account has.
    pub fn gold(&self) -> i64 {
        self.gold
    }

    /// How much free experience the account has.
    pub fn free_xp(&self) -> i64 {
        self.free_xp
    }

    /// The experience the vehicle of this integer descriptor earned.
    pub fn vehicle_xp(&self, vehicle: i64) -> i64 {
        self.vehicle_xp.get(&vehicle).copied().unwrap_or(0)
    }

    /// The `vehTypeXP` of the account's stats: the experience of each vehicle that earned some.
    pub fn vehicle_xp_data(&self) -> Value {
        Value::Dict(self.vehicle_xp.iter()
            .map(|(&vehicle, &xp)| (Value::from(vehicle), Value::from(xp)))
            .collect())
    }

    /// The integer descriptors of the items the account researched.
    pub fn researched(&self) -> impl Iterator<Item = i64> + '_ {
        self.researched.iter().copied()
    }

    /// The vehicles the account bought, as `<nation>:<name>`, in the order it bought them.
    pub fn bought_vehicles(&self) -> &[String] {
        &self.bought_vehicles
    }

    /// Keep that the account researched these items, of the vehicle of this integer
    /// descriptor, for this much experience: the vehicle's own is spent first, then the
    /// free experience, as the client's `makeCostCtx` counts it.
    pub fn research(&mut self, vehicle: i64, xp_cost: i64, items: impl IntoIterator<Item = i64>) -> io::Result<()> {

        let vehicle_xp = self.vehicle_xp(vehicle);
        let spent_vehicle_xp = vehicle_xp.min(xp_cost);

        if spent_vehicle_xp > 0 {
            self.vehicle_xp.insert(vehicle, vehicle_xp - spent_vehicle_xp);
        }
        self.free_xp -= xp_cost - spent_vehicle_xp;
        self.researched.extend(items);

        self.save()

    }

    /// Keep that the account bought a vehicle, `<nation>:<name>`, for this many credits and gold.
    pub fn buy_vehicle(&mut self, vehicle: &str, credits: i64, gold: i64) -> io::Result<()> {

        self.credits -= credits;
        self.gold -= gold;
        self.bought_vehicles.push(vehicle.to_string());

        self.save()

    }

    // -- The item stock --

    /// How many of this item, by integer descriptor, the account owns outside its vehicles.
    pub fn item_count(&self, item: i64) -> i64 {
        self.item_stock.get(&item).copied().unwrap_or(0)
    }

    /// The items the account owns outside its vehicles, as `(integer descriptor, count)`.
    pub fn item_stock(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        self.item_stock.iter().map(|(&item, &count)| (item, count))
    }

    /// Give the account this many of an item, which must be at least one. For the items
    /// the account is given rather than buys.
    #[allow(dead_code)]
    pub fn add_item(&mut self, item: i64, count: i64) -> io::Result<Result<(), Refusal>> {

        if count < 1 {
            return Ok(Err(Refusal::WrongArgs("the count is not positive")));
        }

        self.change_stock(0, 0, &[(item, count)])

    }

    /// Take this many of an item off the account, which must be at least one and no more
    /// than it has. For the items the account uses up rather than sells.
    #[allow(dead_code)]
    pub fn remove_item(&mut self, item: i64, count: i64) -> io::Result<Result<(), Refusal>> {

        if count < 1 {
            return Ok(Err(Refusal::WrongArgs("the count is not positive")));
        }

        self.change_stock(0, 0, &[(item, -count)])

    }

    /// Change the balances and the stock in one save, these amounts of credits and gold
    /// and these counts of items, by integer descriptor, being added or, negative,
    /// taken off. Nothing changes if a balance or a count would go below zero.
    pub fn change_stock(&mut self, credits: i64, gold: i64, items: &[(i64, i64)]) -> io::Result<Result<(), Refusal>> {
        self.commit_stock(credits, gold, items, None)
    }

    /// Commit a loadout together with its stock changes and cost.
    pub fn change_loadout(
        &mut self,
        vehicle: &str,
        setups: &VehicleSetups,
        credits: i64,
        gold: i64,
        items: &[(i64, i64)],
    ) -> io::Result<Result<(), Refusal>> {
        self.commit_stock(credits, gold, items, Some((vehicle, setups)))
    }

    /// Validate stock changes, save the resulting account and only then publish it.
    fn commit_stock(
        &mut self,
        credits: i64,
        gold: i64,
        items: &[(i64, i64)],
        loadout: Option<(&str, &VehicleSetups)>,
    ) -> io::Result<Result<(), Refusal>> {

        let mut changes = BTreeMap::new();
        for &(item, change) in items {
            *changes.entry(item).or_insert(0i64) += change;
        }

        if self.credits.saturating_add(credits) < 0 || self.gold.saturating_add(gold) < 0 {
            return Ok(Err(Refusal::Failure("not enough money")));
        }
        if changes.iter().any(|(&item, &change)| self.item_count(item).saturating_add(change) < 0) {
            return Ok(Err(Refusal::Failure("not enough items")));
        }

        let mut next = self.clone();
        next.credits = self.credits.saturating_add(credits);
        next.gold = self.gold.saturating_add(gold);

        for (item, change) in changes {
            let count = self.item_count(item).saturating_add(change);
            if count > 0 {
                next.item_stock.insert(item, count);
            } else {
                next.item_stock.remove(&item);
            }
        }
        if let Some((vehicle, setups)) = loadout {
            next.vehicle_setups.insert(vehicle.to_string(), setups.clone());
        }

        next.save()?;
        *self = next;
        Ok(Ok(()))

    }

    // -- The vehicles' loadouts --

    /// The loadouts and settings the vehicle of this qualified name has kept, if they ever
    /// changed.
    pub fn vehicle_setups(&self, vehicle: &str) -> Option<&VehicleSetups> {
        self.vehicle_setups.get(vehicle)
    }

    /// Keep the loadouts and settings of the vehicle of this qualified name.
    pub fn set_vehicle_setups(&mut self, vehicle: &str, setups: &VehicleSetups) -> io::Result<()> {

        let mut next = self.clone();
        next.vehicle_setups.insert(vehicle.to_string(), setups.clone());
        next.save()?;
        *self = next;
        Ok(())

    }

    // -- The customization --

    /// How many of this customization item, by integer descriptor, the account owns bound
    /// to the vehicle of this key: a vehicle type's integer descriptor, 0 for no vehicle.
    pub fn customization_count(&self, item: i64, vehicle_key: i64) -> i64 {
        self.customization_items.get(&item)
            .and_then(|counts| counts.get(&vehicle_key))
            .copied()
            .unwrap_or(0)
    }

    /// The customization items the account owns outside its vehicles' outfits, as `(integer
    /// descriptor, vehicle key, count)`.
    pub fn customization_items(&self) -> impl Iterator<Item = (i64, i64, i64)> + '_ {
        self.customization_items.iter()
            .flat_map(|(&item, counts)| counts.iter().map(move |(&vehicle_key, &count)| (item, vehicle_key, count)))
    }

    /// The outfits the vehicle of this type descriptor wears, by season, as the bytes the
    /// client sent.
    pub fn vehicle_outfits(&self, vehicle: i64) -> impl Iterator<Item = (SeasonType, &[u8])> + '_ {
        self.outfits.get(&vehicle).into_iter()
            .flat_map(|seasons| seasons.iter().map(|(&season, outfit)| (season, outfit.as_slice())))
    }

    /// The type descriptors of the vehicles that wear an outfit.
    pub fn outfit_vehicles(&self) -> impl Iterator<Item = i64> + '_ {
        self.outfits.keys().copied()
    }

    /// Change the balances, the customization items and the outfits of one vehicle in one
    /// save: these amounts of credits and gold are added or, negative, taken off; each
    /// `(integer descriptor, vehicle key, change)` adds to or takes from the count of an
    /// item; each `(season, outfit)` sets the outfit of the vehicle of this type descriptor
    /// in that season, or with `None` takes it off. Nothing changes if a balance or a count
    /// would go below zero.
    pub fn change_styling(
        &mut self,
        credits: i64,
        gold: i64,
        items: &[(i64, i64, i64)],
        vehicle: i64,
        outfits: &[(SeasonType, Option<Vec<u8>>)],
    ) -> io::Result<Result<(), Refusal>> {

        let mut changes = BTreeMap::new();
        for &(item, vehicle_key, change) in items {
            *changes.entry((item, vehicle_key)).or_insert(0i64) += change;
        }

        if self.credits.saturating_add(credits) < 0 || self.gold.saturating_add(gold) < 0 {
            return Ok(Err(Refusal::Failure("not enough money")));
        }
        if changes.iter().any(|(&(item, vehicle_key), &change)| self.customization_count(item, vehicle_key).saturating_add(change) < 0) {
            return Ok(Err(Refusal::Failure("not enough items")));
        }

        self.credits += credits;
        self.gold += gold;

        for (&(item, vehicle_key), &change) in &changes {

            let count = self.customization_count(item, vehicle_key).saturating_add(change);
            let counts = self.customization_items.entry(item).or_default();

            if count > 0 {
                counts.insert(vehicle_key, count);
            } else {
                counts.remove(&vehicle_key);
            }

            if counts.is_empty() {
                self.customization_items.remove(&item);
            }

        }

        for (season, outfit) in outfits {

            let seasons = self.outfits.entry(vehicle).or_default();

            match outfit {
                Some(outfit) => seasons.insert(*season, outfit.clone()),
                None => seasons.remove(season),
            };

            if seasons.is_empty() {
                self.outfits.remove(&vehicle);
            }

        }

        self.save().map(Ok)

    }

    /// Write it to its file, if it has one.
    fn save(&self) -> io::Result<()> {

        let Some(path) = &self.path else { return Ok(()) };

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let json = json!({
            "credits": self.credits,
            "gold": self.gold,
            "free_xp": self.free_xp,
            "vehicle_xp": self.vehicle_xp.iter()
                .map(|(key, xp)| (key.to_string(), json!(xp)))
                .collect::<serde_json::Map<_, _>>(),
            "researched": self.researched,
            "bought_vehicles": self.bought_vehicles,
            "shared_loadout_stock": true,
            "item_stock": self.item_stock.iter()
                .map(|(key, count)| (key.to_string(), json!(count)))
                .collect::<serde_json::Map<_, _>>(),
            "vehicle_setups": self.vehicle_setups.iter()
                .map(|(name, setups)| (name.clone(), setups.to_json()))
                .collect::<serde_json::Map<_, _>>(),
            "customization_items": self.customization_items.iter()
                .map(|(item, counts)| (item.to_string(), json!(counts.iter()
                    .map(|(vehicle_key, count)| (vehicle_key.to_string(), json!(count)))
                    .collect::<serde_json::Map<_, _>>())))
                .collect::<serde_json::Map<_, _>>(),
            "outfits": self.outfits.iter()
                .map(|(vehicle, seasons)| (vehicle.to_string(), json!(seasons.iter()
                    .map(|(season, outfit)| ((*season as i64).to_string(), json!(to_hex(outfit))))
                    .collect::<serde_json::Map<_, _>>())))
                .collect::<serde_json::Map<_, _>>(),
        });

        let bytes = serde_json::to_vec_pretty(&json).map_err(io::Error::other)?;
        let mut temporary_name = path.as_os_str().to_os_string();
        temporary_name.push(format!(".{:016x}.tmp", rand::random::<u64>()));
        let temporary = PathBuf::from(temporary_name);
        let mut file = fs::File::create_new(&temporary)?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);

        let result = written.and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result

    }

}

/// Bytes as lowercase hexadecimal text, which the state file keeps outfits as.
fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes of this hexadecimal text, if it is one.
fn from_hex(text: &str) -> Option<Vec<u8>> {

    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }

    (0..text.len()).step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok())
        .collect()

}


#[cfg(test)]
mod tests {

    use super::*;

    /// A state file of this test, not there yet.
    fn temp_path(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("wot-state-test-{name}-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        path
    }

    /// The stock and the vehicles' setups are kept, and read again by a later session.
    #[test]
    fn stock_and_setups_round_trip() {

        let path = temp_path("round-trip");
        let mut state = AccountState::load(Some(&path)).unwrap();

        state.change_stock(-500, -2, &[(513, 30), (769, 5), (513, -10)]).unwrap().unwrap();
        state.set_vehicle_setups("ussr:R11_MS-1", &VehicleSetups::new(vec![513, 12])).unwrap();

        let later = AccountState::load(Some(&path)).unwrap();
        assert_eq!(later.credits(), NEW_CREDITS - 500);
        assert_eq!(later.gold(), NEW_GOLD - 2);
        assert_eq!(later.item_stock().collect::<Vec<_>>(), [(513, 20), (769, 5)]);
        assert_eq!(later.vehicle_setups("ussr:R11_MS-1"), Some(&VehicleSetups::new(vec![513, 12])));
        assert_eq!(later.vehicle_setups("ussr:R12_A-20"), None);

        fs::remove_file(&path).unwrap();

    }

    #[test]
    fn failed_loadout_save_changes_neither_stock_nor_setup() {

        let path = temp_path("failed-loadout");
        let backup = path.with_extension("backup");
        let vehicle = "ussr:R11_MS-1";
        let before = VehicleSetups::new(vec![513, 12]);
        let after = VehicleSetups::new(vec![513, 20]);
        let mut state = AccountState::load(Some(&path)).unwrap();
        state.add_item(513, 3).unwrap().unwrap();
        state.set_vehicle_setups(vehicle, &before).unwrap();

        let saved = fs::read(&path).unwrap();
        fs::rename(&path, &backup).unwrap();
        fs::create_dir(&path).unwrap(); // The temporary file can be written, but cannot replace a directory.
        assert!(state.change_loadout(vehicle, &after, -500, 0, &[(513, -3)]).is_err());
        assert_eq!(state.credits(), NEW_CREDITS);
        assert_eq!(state.item_count(513), 3);
        assert_eq!(state.vehicle_setups(vehicle), Some(&before));
        assert_eq!(fs::read(&backup).unwrap(), saved);

        fs::remove_dir(&path).unwrap();
        fs::rename(&backup, &path).unwrap();
        state.change_loadout(vehicle, &after, -500, 0, &[(513, -3)]).unwrap().unwrap();
        let later = AccountState::load(Some(&path)).unwrap();
        assert_eq!(later.credits(), NEW_CREDITS - 500);
        assert_eq!(later.item_count(513), 0);
        assert_eq!(later.vehicle_setups(vehicle), Some(&after));
        fs::remove_file(&path).unwrap();

    }

    #[test]
    fn old_separate_layout_copies_go_to_stock_once() {

        let path = temp_path("shared-loadouts");
        fs::write(&path, br#"{
            "item_stock": {"513": 2, "521": 3},
            "vehicle_setups": {"ussr:R11_MS-1": {
                "shells": [513, 12, 769, 1],
                "shells_layouts": [[513, 12, 769, 1], [513, 8, 1025, 3]],
                "eqs": [523, 523, 0],
                "eqs_layouts": [[523, 523, 0], [0, 523, 0]],
                "boosters": [779],
                "boosters_layouts": [[779], [779]],
                "devices_layouts": [[521, 0, 0], [0, 521, 0]]
            }}
        }"#).unwrap();
        let mut state = AccountState::load(Some(&path)).unwrap();
        let stock = [(513, 10), (521, 4), (523, 1), (779, 1)];
        assert_eq!(state.item_stock().collect::<Vec<_>>(), stock);
        assert_eq!(state.vehicle_setups("ussr:R11_MS-1").unwrap().installed_shells(), [513, 12, 769, 1, 1025, 3]);

        state.change_stock(-1, 0, &[]).unwrap().unwrap();
        let later = AccountState::load(Some(&path)).unwrap();
        assert_eq!(later.item_stock().collect::<Vec<_>>(), stock);
        assert_eq!(later.vehicle_setups("ussr:R11_MS-1"), state.vehicle_setups("ussr:R11_MS-1"));
        fs::remove_file(&path).unwrap();

    }

    /// A state file of an older server, without the stock and the setups, still loads.
    #[test]
    fn older_file_without_stock() {

        let path = temp_path("older");
        fs::write(&path, br#"{"credits": 7, "gold": 3, "free_xp": 1}"#).unwrap();

        let state = AccountState::load(Some(&path)).unwrap();
        assert_eq!(state.credits(), 7);
        assert_eq!(state.item_stock().count(), 0);
        assert_eq!(state.vehicle_setups("ussr:R11_MS-1"), None);

        fs::remove_file(&path).unwrap();

    }

    /// The customization items and the outfits are kept, and read again by a later session;
    /// a file of an older server has none, and bad entries are left out.
    #[test]
    fn customization_round_trip() {

        let path = temp_path("customization");
        let mut state = AccountState::load(Some(&path)).unwrap();

        let outfit = vec![0x04, 0x10, 0xAC, 0x02];
        state.change_styling(-100, -5, &[(4_300, 0, 3), (4_300, 777, 1), (5_000, 0, 2), (5_000, 0, -1)], 777, &[
            (SeasonType::Winter, Some(outfit.clone())),
            (SeasonType::All, Some(vec![0x04, 0x02, 0x01, 0x01, 0xC8, 0x01])),
        ]).unwrap().unwrap();

        let later = AccountState::load(Some(&path)).unwrap();
        assert_eq!(later.credits(), NEW_CREDITS - 100);
        assert_eq!(later.gold(), NEW_GOLD - 5);
        assert_eq!(later.customization_items().collect::<Vec<_>>(), [(4_300, 0, 3), (4_300, 777, 1), (5_000, 0, 1)]);
        assert_eq!(later.vehicle_outfits(777).collect::<Vec<_>>(), [
            (SeasonType::Winter, &outfit[..]),
            (SeasonType::All, &[0x04, 0x02, 0x01, 0x01, 0xC8, 0x01][..]),
        ]);
        assert_eq!(later.outfit_vehicles().collect::<Vec<_>>(), [777]);

        // Taking everything away leaves nothing in the file.
        let mut later = later;
        later.change_styling(0, 0, &[(4_300, 0, -3), (4_300, 777, -1), (5_000, 0, -1)], 777, &[
            (SeasonType::Winter, None),
            (SeasonType::All, None),
        ]).unwrap().unwrap();

        let empty = AccountState::load(Some(&path)).unwrap();
        assert_eq!(empty.customization_items().count(), 0);
        assert_eq!(empty.outfit_vehicles().count(), 0);

        fs::remove_file(&path).unwrap();

    }

    /// Files without the customization, or with bad entries of it, still load.
    #[test]
    fn older_file_without_customization() {

        let path = temp_path("older-customization");
        fs::write(&path, br#"{"credits": 7}"#).unwrap();
        let state = AccountState::load(Some(&path)).unwrap();
        assert_eq!(state.customization_items().count(), 0);
        assert_eq!(state.outfit_vehicles().count(), 0);

        fs::write(&path, br#"{"customization_items": {"x": {"0": 1}, "100": {"0": 0, "y": 2, "5": 3}},
            "outfits": {"7": {"1": "041005", "3": "041005", "2": "zz", "4": "", "8": "0410"}, "q": {"1": "04"}}}"#).unwrap();
        let state = AccountState::load(Some(&path)).unwrap();
        assert_eq!(state.customization_items().collect::<Vec<_>>(), [(100, 5, 3)]);
        assert_eq!(state.vehicle_outfits(7).collect::<Vec<_>>(), [
            (SeasonType::Winter, &[0x04, 0x10, 0x05][..]),
            (SeasonType::Event, &[0x04, 0x10][..]),
        ]);

        fs::remove_file(&path).unwrap();

    }

    /// A change that would take a balance or a count below zero changes nothing.
    #[test]
    fn customization_never_goes_below_zero() {

        let mut state = AccountState::default();
        state.change_styling(0, 0, &[(100, 0, 2)], 7, &[(SeasonType::Winter, Some(vec![4, 0x10, 5]))]).unwrap().unwrap();

        let too_many = state.change_styling(50, 0, &[(100, 0, -3)], 7, &[(SeasonType::Winter, None)]).unwrap();
        assert_eq!(too_many, Err(Refusal::Failure("not enough items")));
        let too_poor = state.change_styling(-NEW_CREDITS - 1, 0, &[(100, 0, 1)], 7, &[(SeasonType::Summer, Some(vec![4, 0x10, 6]))]).unwrap();
        assert_eq!(too_poor, Err(Refusal::Failure("not enough money")));

        assert_eq!(state.credits(), NEW_CREDITS);
        assert_eq!(state.customization_count(100, 0), 2);
        assert_eq!(state.vehicle_outfits(7).count(), 1);

    }

    /// Nothing is taken below zero, and a refusal changes nothing.
    #[test]
    fn stock_never_goes_below_zero() {

        let mut state = AccountState::default();
        state.add_item(513, 3).unwrap().unwrap();

        assert_eq!(state.remove_item(513, 4).unwrap(), Err(Refusal::Failure("not enough items")));
        assert_eq!(state.remove_item(769, 1).unwrap(), Err(Refusal::Failure("not enough items")));
        assert_eq!(state.add_item(513, 0).unwrap(), Err(Refusal::WrongArgs("the count is not positive")));
        assert_eq!(state.change_stock(-NEW_CREDITS - 1, 0, &[(513, 1)]).unwrap(), Err(Refusal::Failure("not enough money")));
        assert_eq!(state.change_stock(0, -NEW_GOLD - 1, &[]).unwrap(), Err(Refusal::Failure("not enough money")));
        assert_eq!(state.item_count(513), 3);
        assert_eq!(state.credits(), NEW_CREDITS);

        state.remove_item(513, 3).unwrap().unwrap();
        assert_eq!(state.item_count(513), 0);
        assert_eq!(state.item_stock().count(), 0);

    }

}
