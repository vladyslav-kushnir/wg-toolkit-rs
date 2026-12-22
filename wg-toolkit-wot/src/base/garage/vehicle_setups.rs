//! What the account keeps of one vehicle's loadouts: its shells, equipment, boosters,
//! optional devices, the layouts of each and its settings. The account state keeps one
//! per vehicle that changed from the default, by the vehicle's qualified name, and the
//! garage's inventory tables are built from it.
//!
//! Each layout list holds one layout per setup index, as the client's inventory tables
//! (`shellsLayout`, `eqsLayout`, `boostersLayout`, `devicesLayout`) do: every layout is a
//! flat list of integers, `[shell, count, ...]` for shells, the item descriptors for the
//! others. A vehicle has a single setup until it is switched to another: each group of
//! setups ([`SetupGroup`]) is on one of its setups, and the items the vehicle carries
//! (`shells`, `eqs`, `boosters`, the devices it wears) are those of that setup's layout.
//! The layouts of the other setups stay as they are, sharing the vehicle's installed stock.

use std::collections::BTreeMap;

use serde_json::{json, Value as Json};

use super::setup_group::{SetupGroup, SETUP_CAPACITY};


/// The `VEHICLE_SETTINGS_FLAG`s of a vehicle that was just bought: auto repair, auto
/// load and auto equip, as the server has always sent them. Our choice.
const DEFAULT_SETTINGS: i64 = 14;

/// Every `VEHICLE_SETTINGS_FLAG` the client knows, from `NONE` upwards: experience to
/// tankman, auto repair, auto load, auto equip, group 0, original crew, no battle, auto
/// equip boosters, auto rent customization and auto return. From decompiled source,
/// `AccountCommands.py:308-319`.
const KNOWN_SETTINGS: i64 = 1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 256 | 512;

/// A vehicle's kept loadouts and settings, see the module's documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehicleSetups {
    /// The shells the vehicle carries, `[shell, count, ...]` with the shells' integer
    /// descriptors: the inventory's `shells` table, and what its battles load.
    shells: Vec<i64>,
    /// The shells layout of each setup, `[shell, count, ...]`: the inventory's
    /// `shellsLayout` of the vehicle's turret and gun.
    shells_layouts: Vec<Vec<i64>>,
    /// The consumables the vehicle carries, by integer descriptor, one per consumable
    /// slot, `0` for a slot with none: the inventory's `eqs` table, and the layout of the
    /// setup it is on.
    eqs: Vec<i64>,
    /// The consumables layout of each setup, by integer descriptor, `0` for an empty
    /// slot: the inventory's `eqsLayout`.
    eqs_layouts: Vec<Vec<i64>>,
    /// The battle boosters the vehicle carries, by integer descriptor, one per booster
    /// slot, `0` for a slot with none: the inventory's `boosters` table.
    boosters: Vec<i64>,
    /// The battle boosters layout of each setup, by integer descriptor, `0` for an empty
    /// slot: the inventory's `boostersLayout`.
    boosters_layouts: Vec<Vec<i64>>,
    /// The optional devices layout of each setup, by integer descriptor, `0` for an empty
    /// slot, in the order of the vehicle's slots: the inventory's `devicesLayout`, of
    /// which the setup the vehicle is on gives the devices its compact descriptor carries.
    devices_layouts: Vec<Vec<i64>>,
    /// The setup each group of setups is on, as an index in its layouts: absent is the
    /// first. The inventory's `layoutIndexes`.
    layout_indexes: BTreeMap<SetupGroup, usize>,
    /// The groups of setups whose switching before a battle is disabled, in the order they
    /// were disabled. The fourth entry of the vehicle's `postProgression`.
    disabled_switches: Vec<SetupGroup>,
    /// The vehicle's `VEHICLE_SETTINGS_FLAG`s: auto repair, auto load...
    settings: i64,
}

impl VehicleSetups {

    /// The setups of a vehicle as it is bought: these shells, in a single setup, nothing
    /// else mounted, and the default settings.
    pub fn new(shells: Vec<i64>) -> Self {
        Self {
            shells_layouts: vec![shells.clone()],
            shells,
            eqs: Vec::new(),
            eqs_layouts: vec![Vec::new()],
            boosters: Vec::new(),
            boosters_layouts: vec![Vec::new()],
            devices_layouts: vec![Vec::new()],
            layout_indexes: BTreeMap::new(),
            disabled_switches: Vec::new(),
            settings: DEFAULT_SETTINGS,
        }
    }

    /// The setups of this saved record, if it has shells, the other keys it lacks being
    /// those of a new vehicle's.
    pub fn from_json(json: &Json) -> Option<Self> {

        let mut setups = Self::new(Self::read_ints(&json["shells"])?);

        if let Some(layouts) = Self::read_lists(&json["shells_layouts"]) {
            setups.shells_layouts = layouts;
        }
        if let Some(eqs) = Self::read_ints(&json["eqs"]) {
            setups.eqs = eqs;
            setups.eqs_layouts[0].clone_from(&setups.eqs);
        }
        if let Some(layouts) = Self::read_lists(&json["eqs_layouts"]) {
            setups.eqs_layouts = layouts;
        }
        if let Some(boosters) = Self::read_ints(&json["boosters"]) {
            setups.boosters = boosters;
            setups.boosters_layouts[0].clone_from(&setups.boosters);
        }
        if let Some(layouts) = Self::read_lists(&json["boosters_layouts"]) {
            setups.boosters_layouts = layouts;
        }
        if let Some(layouts) = Self::read_lists(&json["devices_layouts"]) {
            setups.devices_layouts = layouts;
        }
        if let Some(switches) = Self::read_ints(&json["disabled_switches"]) {
            setups.disabled_switches = switches.into_iter().filter_map(SetupGroup::from_wire).collect();
        }

        for (key, index) in json["layout_indexes"].as_object().into_iter().flatten() {
            let group = key.parse().ok().and_then(SetupGroup::from_wire);
            let index = index.as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .filter(|&index| index < SETUP_CAPACITY);
            if let (Some(group), Some(index)) = (group, index) {
                setups.layout_indexes.insert(group, index);
            }
        }

        // A saved index past the layouts the vehicle has makes them.
        for group in SetupGroup::ALL {
            setups.make_layouts(group, setups.active_setup(group));
        }

        setups.settings = json["settings"].as_i64().unwrap_or(setups.settings);

        Some(setups)

    }

    /// A list of integers of a saved record, if it is one.
    fn read_ints(json: &Json) -> Option<Vec<i64>> {
        json.as_array()?.iter().map(Json::as_i64).collect()
    }

    /// A list of lists of integers of a saved record, if it is one.
    fn read_lists(json: &Json) -> Option<Vec<Vec<i64>>> {
        json.as_array()?.iter().map(Self::read_ints).collect()
    }

    /// The saved record of these setups.
    pub fn to_json(&self) -> Json {
        json!({
            "shells": self.shells,
            "shells_layouts": self.shells_layouts,
            "eqs": self.eqs,
            "eqs_layouts": self.eqs_layouts,
            "boosters": self.boosters,
            "boosters_layouts": self.boosters_layouts,
            "devices_layouts": self.devices_layouts,
            "layout_indexes": self.layout_indexes.iter()
                .map(|(group, index)| (group.wire().to_string(), json!(index)))
                .collect::<serde_json::Map<_, _>>(),
            "disabled_switches": self.disabled_switches.iter().map(|group| group.wire()).collect::<Vec<_>>(),
            "settings": self.settings,
        })
    }

    /// The change in copies reserved on the vehicle, per item, between these setups and
    /// their replacement. Alternate layouts share copies: only the largest count of an
    /// item in any single layout is reserved. From decompiled `vehicle_equipment.py:758-766`
    /// and `:820-826`.
    pub fn reservation_changes(&self, next: &Self) -> BTreeMap<i64, i64> {

        let mut changes = Self::maximum_counts(next.item_counts_by_layout());
        for (item, count) in Self::maximum_counts(self.item_counts_by_layout()) {
            *changes.entry(item).or_default() -= count;
        }
        changes.retain(|_, count| *count != 0);
        changes

    }

    /// Copies the previous per-layout ownership model reserved beyond the shared maximum.
    pub fn legacy_surplus(&self) -> BTreeMap<i64, i64> {

        let mut surplus = BTreeMap::new();
        for (item, count) in self.item_counts_by_layout().flatten() {
            let total = surplus.entry(item).or_insert(0i64);
            *total = total.saturating_add(count);
        }
        for (item, count) in Self::maximum_counts(self.item_counts_by_layout()) {
            *surplus.entry(item).or_default() -= count;
        }
        surplus.retain(|_, count| *count > 0);
        surplus

    }

    /// Counts in each independent layout. Shells, consumables, boosters and devices have
    /// distinct item descriptors.
    fn item_counts_by_layout(&self) -> impl Iterator<Item = BTreeMap<i64, i64>> + '_ {
        self.shells_layouts.iter()
            .map(|layout| Self::count_items(Self::layout_shell_counts(layout)))
            .chain(self.eqs_layouts.iter().chain(&self.boosters_layouts).chain(&self.devices_layouts)
                .map(|layout| Self::count_items(layout.iter().map(|&item| (item, 1)))))
    }

    /// Counts of the nonempty items in one layout.
    fn count_items(items: impl Iterator<Item = (i64, i64)>) -> BTreeMap<i64, i64> {

        let mut counts = BTreeMap::new();
        for (item, count) in items.filter(|&(item, count)| item > 0 && count > 0) {
            let total = counts.entry(item).or_insert(0i64);
            *total = total.saturating_add(count);
        }
        counts

    }

    /// The installed count of each item, shared between layouts.
    fn maximum_counts(layouts: impl Iterator<Item = BTreeMap<i64, i64>>) -> BTreeMap<i64, i64> {

        let mut counts = BTreeMap::new();
        for (item, count) in layouts.flatten() {
            let maximum = counts.entry(item).or_insert(0i64);
            *maximum = (*maximum).max(count);
        }
        counts

    }

    // -- Its shells --

    /// The shells it carries, `[shell, count, ...]`.
    pub fn shells(&self) -> &[i64] {
        &self.shells
    }

    /// The shells layout of each setup, each `[shell, count, ...]`.
    pub fn shells_layouts(&self) -> &[Vec<i64>] {
        &self.shells_layouts
    }

    /// All shells installed on the vehicle. The client clips each layout to these counts
    /// when it reconstructs its setups (`vehicle_equipment.py:466-494`).
    pub fn installed_shells(&self) -> Vec<i64> {
        if self.shells_layouts.len() == 1 {
            return self.shells.clone();
        }
        Self::maximum_counts(self.shells_layouts.iter()
            .map(|layout| Self::count_items(Self::layout_shell_counts(layout))))
            .into_iter()
            .flat_map(|(item, count)| [item, count])
            .collect()
    }

    /// How many of this shell it carries, whatever the number of times it is listed.
    #[cfg(test)]
    pub fn shell_count(&self, shell: i64) -> i64 {
        Self::layout_shell_counts(&self.shells)
            .filter(|&(carried, _)| carried == shell)
            .map(|(_, count)| count)
            .sum()
    }

    /// Carry these shells, `[shell, count, ...]`, which are also the layout of the setup
    /// the shells are on.
    pub fn set_shells(&mut self, shells: Vec<i64>) {

        let setup = self.active_setup(SetupGroup::EquipmentAndShells);
        Self::set_layout(&mut self.shells_layouts, setup, shells.clone());

        self.shells = shells;

    }

    /// The shells of the layout of each setup, as `(shell, count)` pairs.
    pub fn layout_shell_counts(layout: &[i64]) -> impl Iterator<Item = (i64, i64)> + '_ {
        layout.chunks_exact(2).map(|pair| (pair[0], pair[1]))
    }

    // -- Its consumables and battle boosters --

    /// The consumables it carries, one per slot, `0` for an empty slot.
    pub fn eqs(&self) -> &[i64] {
        &self.eqs
    }

    /// The consumables layout of each setup.
    pub fn eqs_layouts(&self) -> &[Vec<i64>] {
        &self.eqs_layouts
    }

    /// The battle boosters it carries, one per slot, `0` for an empty slot.
    pub fn boosters(&self) -> &[i64] {
        &self.boosters
    }

    /// The battle boosters layout of each setup.
    pub fn boosters_layouts(&self) -> &[Vec<i64>] {
        &self.boosters_layouts
    }

    /// The installed items available to each layout of one equipment kind. The client
    /// tests membership before applying slot order from the layout (`vehicle_equipment.py:334-341`).
    pub fn installed_equipment(layouts: &[Vec<i64>]) -> Vec<i64> {
        match layouts {
            [layout] => layout.clone(),
            _ => Self::maximum_counts(layouts.iter()
                .map(|layout| Self::count_items(layout.iter().map(|&item| (item, 1)))))
                .into_keys()
                .collect(),
        }
    }

    /// Carry these consumables and these battle boosters, which are also the layouts of
    /// the setups they are on, the setups of equipment and of devices each having its own.
    pub fn set_equipment(&mut self, consumables: Vec<i64>, boosters: Vec<i64>) {

        let consumables_setup = self.active_setup(SetupGroup::EquipmentAndShells);
        let boosters_setup = self.active_setup(SetupGroup::DevicesAndBoosters);

        Self::set_layout(&mut self.eqs_layouts, consumables_setup, consumables.clone());
        Self::set_layout(&mut self.boosters_layouts, boosters_setup, boosters.clone());

        self.eqs = consumables;
        self.boosters = boosters;

    }

    // -- Its optional devices --

    /// The optional devices layout of each setup.
    pub fn devices_layouts(&self) -> &[Vec<i64>] {
        &self.devices_layouts
    }

    /// The optional devices it carries, one per slot, `0` for an empty slot: the layout of
    /// the setup it is on.
    pub fn devices(&self) -> &[i64] {
        self.devices_layouts.get(self.active_setup(SetupGroup::DevicesAndBoosters)).map_or(&[], Vec::as_slice)
    }

    /// Carry these optional devices, the layout of the setup it is on.
    pub fn set_devices(&mut self, devices: Vec<i64>) {
        let setup = self.active_setup(SetupGroup::DevicesAndBoosters);
        Self::set_layout(&mut self.devices_layouts, setup, devices);
    }

    /// Put this layout at the index of the setups, which grow to hold it.
    fn set_layout(layouts: &mut Vec<Vec<i64>>, setup: usize, layout: Vec<i64>) {

        if layouts.len() <= setup {
            layouts.resize(setup + 1, Vec::new());
        }

        layouts[setup] = layout;

    }

    // -- Its setups --

    /// The index of the setup this group of setups is on: the first until it is switched.
    pub fn active_setup(&self, group: SetupGroup) -> usize {
        self.layout_indexes.get(&group).copied().unwrap_or(0)
    }

    /// The setup each group of setups is on, in the order of the groups: the inventory's
    /// `layoutIndexes`, and the battle's `setupsIndexes`.
    pub fn layout_indexes(&self) -> impl Iterator<Item = (SetupGroup, usize)> + '_ {
        SetupGroup::ALL.into_iter().map(|group| (group, self.active_setup(group)))
    }

    /// Switch this group of setups to the setup at this index, which is made, empty, if the
    /// vehicle had no such layout yet. The items it carries are then those of the layouts
    /// of the setup: the shells and consumables for the group of equipment and shells, the
    /// battle boosters for the group of devices and boosters, whose optional devices are
    /// the layout [`Self::devices`] gives. Nothing goes to or comes from the account's
    /// stock: both setups keep their references to the vehicle's items.
    pub fn switch_setup(&mut self, group: SetupGroup, setup: usize) {

        self.make_layouts(group, setup);
        self.layout_indexes.insert(group, setup);

        match group {
            SetupGroup::EquipmentAndShells => {
                self.shells.clone_from(&self.shells_layouts[setup]);
                self.eqs.clone_from(&self.eqs_layouts[setup]);
            }
            SetupGroup::DevicesAndBoosters => {
                self.boosters.clone_from(&self.boosters_layouts[setup]);
            }
        }

    }

    /// Make the layouts of this group of setups up to this index, empty where it had none.
    fn make_layouts(&mut self, group: SetupGroup, setup: usize) {

        let layouts = match group {
            SetupGroup::EquipmentAndShells => [&mut self.shells_layouts, &mut self.eqs_layouts],
            SetupGroup::DevicesAndBoosters => [&mut self.boosters_layouts, &mut self.devices_layouts],
        };

        for layouts in layouts {
            if layouts.len() <= setup {
                layouts.resize(setup + 1, Vec::new());
            }
        }

    }

    /// The groups whose switching before a battle is disabled: the fourth entry of the
    /// vehicle's `postProgression`.
    pub fn disabled_switches(&self) -> &[SetupGroup] {
        &self.disabled_switches
    }

    /// Disable switching this group of setups before a battle, or enable it again. Whether
    /// it is disabled now.
    pub fn toggle_switch(&mut self, group: SetupGroup) -> bool {

        match self.disabled_switches.iter().position(|&disabled| disabled == group) {
            Some(index) => {
                self.disabled_switches.remove(index);
                false
            }
            None => {
                self.disabled_switches.push(group);
                true
            }
        }

    }

    // -- Its settings --

    /// Its `VEHICLE_SETTINGS_FLAG`s.
    pub fn settings(&self) -> i64 {
        self.settings
    }

    /// Whether this is one `VEHICLE_SETTINGS_FLAG` the client knows.
    pub fn is_setting(flag: i64) -> bool {
        flag > 0 && flag & (flag - 1) == 0 && flag & KNOWN_SETTINGS == flag
    }

    /// Turn this `VEHICLE_SETTINGS_FLAG` on or off, if it is a known one. Whether it was.
    pub fn set_setting(&mut self, flag: i64, enabled: bool) -> bool {

        if !Self::is_setting(flag) {
            return false;
        }

        if enabled {
            self.settings |= flag;
        } else {
            self.settings &= !flag;
        }

        true

    }

}


#[cfg(test)]
mod tests {

    use super::*;

    /// Every kept list survives being saved and read back.
    #[test]
    fn record_round_trip() {

        let mut setups = VehicleSetups::new(vec![513, 10, 769, 20]);
        setups.set_shells(vec![513, 5, 769, 25]);
        setups.set_setting(4, false);
        setups.eqs = vec![1, 2, 3];
        setups.eqs_layouts = vec![vec![1, 2], vec![3]];
        setups.boosters_layouts = vec![vec![7]];
        setups.devices_layouts = vec![vec![9, 10]];
        setups.layout_indexes.insert(SetupGroup::EquipmentAndShells, 1);
        setups.disabled_switches = vec![SetupGroup::DevicesAndBoosters];
        setups.make_layouts(SetupGroup::EquipmentAndShells, 1);

        let json = serde_json::from_slice::<Json>(&serde_json::to_vec(&setups.to_json()).unwrap()).unwrap();

        assert_eq!(VehicleSetups::from_json(&json), Some(setups));

    }

    /// A record of an older server, with only its shells, reads with the other keys of a
    /// new vehicle's; one without shells is not read.
    #[test]
    fn record_without_new_keys() {

        let setups = VehicleSetups::from_json(&json!({"shells": [513, 10]})).unwrap();

        assert_eq!(setups, VehicleSetups::new(vec![513, 10]));
        assert_eq!(VehicleSetups::from_json(&json!({"settings": 2})), None);
        assert_eq!(VehicleSetups::from_json(&json!({"shells": [513, "ten"]})), None);

    }

    #[test]
    fn shells_are_the_first_layout() {

        let mut setups = VehicleSetups::new(vec![513, 10, 769, 20]);
        setups.set_shells(vec![513, 30, 769, 0]);

        assert_eq!(setups.shells(), [513, 30, 769, 0]);
        assert_eq!(setups.shells_layouts(), [vec![513, 30, 769, 0]]);
        assert_eq!(setups.shell_count(513), 30);
        assert_eq!(setups.shell_count(1025), 0);

    }

    /// Equipment and devices are kept as what the vehicle carries and as the layout of the
    /// setup it is on, each group of setups having its own: consumables with the shells,
    /// battle boosters with the devices. All of it survives being saved and read back.
    #[test]
    fn equipment_and_devices_are_the_active_layouts() {

        let mut setups = VehicleSetups::new(Vec::new());
        assert!(setups.eqs().is_empty() && setups.boosters().is_empty() && setups.devices().is_empty());

        setups.set_equipment(vec![1531, 0, 507], vec![4107]);
        setups.set_devices(vec![2379, 0, 4251]);

        assert_eq!(setups.eqs(), [1531, 0, 507]);
        assert_eq!(setups.boosters(), [4107]);
        assert_eq!(setups.devices(), [2379, 0, 4251]);
        assert_eq!(setups.eqs_layouts(), [vec![1531, 0, 507]]);
        assert_eq!(setups.boosters_layouts(), [vec![4107]]);
        assert_eq!(setups.devices_layouts(), [vec![2379, 0, 4251]]);

        // On the second setup of the devices' group, a layout is added beside the first; the
        // consumables' group stays on its first.
        setups.layout_indexes.insert(SetupGroup::DevicesAndBoosters, 1);
        setups.set_devices(vec![0, 2379, 0]);
        setups.set_equipment(vec![1531, 1019, 507], vec![0]);

        assert_eq!(setups.devices(), [0, 2379, 0]);
        assert_eq!(setups.devices_layouts(), [vec![2379, 0, 4251], vec![0, 2379, 0]]);
        assert_eq!(setups.eqs_layouts(), [vec![1531, 1019, 507]]);
        assert_eq!(setups.boosters_layouts(), [vec![4107], vec![0]]);

        let json = serde_json::from_slice::<Json>(&serde_json::to_vec(&setups.to_json()).unwrap()).unwrap();
        assert_eq!(VehicleSetups::from_json(&json), Some(setups));

    }

    /// Switching a group makes its second setup, empty, and carries its layouts; what the
    /// vehicle then sets goes to that setup, and the first keeps what it had. The other
    /// group stays where it was.
    #[test]
    fn switching_setups() {

        let mut setups = VehicleSetups::new(vec![513, 10, 769, 20]);
        setups.set_equipment(vec![1531, 1019], vec![4107]);
        setups.set_devices(vec![2379]);

        setups.switch_setup(SetupGroup::EquipmentAndShells, 1);

        assert_eq!(setups.active_setup(SetupGroup::EquipmentAndShells), 1);
        assert_eq!(setups.active_setup(SetupGroup::DevicesAndBoosters), 0);
        assert!(setups.shells().is_empty() && setups.eqs().is_empty());
        assert_eq!(setups.shells_layouts(), [vec![513, 10, 769, 20], vec![]]);
        assert_eq!(setups.eqs_layouts(), [vec![1531, 1019], vec![]]);
        // The devices' group, on its first setup, is untouched, and so are the boosters.
        assert_eq!(setups.boosters(), [4107]);
        assert_eq!(setups.devices(), [2379]);
        assert_eq!(setups.devices_layouts(), [vec![2379]]);

        setups.set_shells(vec![513, 7]);
        setups.set_equipment(vec![0, 507], vec![4107]);

        assert_eq!(setups.shells_layouts(), [vec![513, 10, 769, 20], vec![513, 7]]);
        assert_eq!(setups.eqs_layouts(), [vec![1531, 1019], vec![0, 507]]);

        setups.switch_setup(SetupGroup::EquipmentAndShells, 0);

        assert_eq!(setups.shells(), [513, 10, 769, 20]);
        assert_eq!(setups.eqs(), [1531, 1019]);

        setups.switch_setup(SetupGroup::DevicesAndBoosters, 1);
        setups.set_devices(vec![0, 4251]);

        assert_eq!(setups.devices(), [0, 4251]);
        assert!(setups.boosters().is_empty());
        assert_eq!(setups.devices_layouts(), [vec![2379], vec![0, 4251]]);
        assert_eq!(setups.layout_indexes().collect::<Vec<_>>(), [
            (SetupGroup::EquipmentAndShells, 0),
            (SetupGroup::DevicesAndBoosters, 1),
        ]);

    }

    /// Toggling a group's prebattle switch disables it, and again enables it.
    #[test]
    fn toggling_the_prebattle_switch() {

        let mut setups = VehicleSetups::new(Vec::new());
        assert!(setups.disabled_switches().is_empty());

        assert!(setups.toggle_switch(SetupGroup::EquipmentAndShells));
        assert!(setups.toggle_switch(SetupGroup::DevicesAndBoosters));
        assert_eq!(setups.disabled_switches(), [SetupGroup::EquipmentAndShells, SetupGroup::DevicesAndBoosters]);

        assert!(!setups.toggle_switch(SetupGroup::EquipmentAndShells));
        assert_eq!(setups.disabled_switches(), [SetupGroup::DevicesAndBoosters]);

    }

    /// A record keeps the setups the groups are on, what each setup holds and the disabled
    /// switches, and one with indexes out of range or of groups there are none of reads
    /// without them.
    #[test]
    fn switched_record() {

        let mut setups = VehicleSetups::new(vec![513, 10]);
        setups.switch_setup(SetupGroup::EquipmentAndShells, 1);
        setups.set_shells(vec![513, 3]);
        setups.switch_setup(SetupGroup::DevicesAndBoosters, 1);
        setups.toggle_switch(SetupGroup::DevicesAndBoosters);

        let json = serde_json::from_slice::<Json>(&serde_json::to_vec(&setups.to_json()).unwrap()).unwrap();
        assert_eq!(json["layout_indexes"], json!({"1": 1, "2": 1}));
        assert_eq!(json["disabled_switches"], json!([2]));
        assert_eq!(VehicleSetups::from_json(&json), Some(setups));

        let json = json!({
            "shells": [513, 10],
            "layout_indexes": {"1": 5, "2": -1, "3": 1, "x": 0},
            "disabled_switches": [1, 7],
        });
        let setups = VehicleSetups::from_json(&json).unwrap();

        assert_eq!(setups.layout_indexes().collect::<Vec<_>>(), [
            (SetupGroup::EquipmentAndShells, 0),
            (SetupGroup::DevicesAndBoosters, 0),
        ]);
        assert_eq!(setups.disabled_switches(), [SetupGroup::EquipmentAndShells]);
        assert_eq!(setups.shells_layouts().len(), 1);

    }

    #[test]
    fn settings_flags() {

        let mut setups = VehicleSetups::new(Vec::new());
        assert_eq!(setups.settings(), 14);

        assert!(setups.set_setting(4, false));
        assert_eq!(setups.settings(), 10);
        assert!(setups.set_setting(512, true));
        assert_eq!(setups.settings(), 522);

        // Only one known flag at a time.
        for flag in [0, -4, 3, 1024, 14] {
            assert!(!setups.set_setting(flag, true), "flag {flag}");
        }
        assert_eq!(setups.settings(), 522);

    }

}
