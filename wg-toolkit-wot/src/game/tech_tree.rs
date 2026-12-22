//! The tech tree: what each vehicle lets an account research, and which vehicles start
//! the trees.
//!
//! A vehicle's definition lists the items its research unlocks, in `<unlocks>` sections
//! of its own and of its modules. The client numbers them in the order it reads them
//! (`VehicleType.unlocksDescrs`, `common/items/vehicles.py`), and asks to research the
//! item at an index of its parent vehicle's list (`Stats.unlock`), so the order here is
//! the client's. The first vehicle of each tree, with no parent, is in the nation's
//! `gui/flash/techtree/<nation>-tree.xml`, as no other vehicle of it unlocks it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;

use tracing::warn;

use wgtk::res::fs::ResFilesystem;
use wgtk::pxml::Element;

use super::item_defs::{self, NATIONS};
use super::items::{IntCompactDescr, ItemType};


/// The sections of a vehicle that hold its simple modules, with the section of the
/// nation's components defining them, and their type. Guns are in their turret, and the
/// turrets are in `turrets<n>`.
const MODULE_SECTIONS: &[(&str, ItemType)] = &[
    ("chassis", ItemType::Chassis),
    ("engines", ItemType::Engine),
    ("fuelTanks", ItemType::FuelTank),
    ("radios", ItemType::Radio),
];

/// The kinds of components a nation defines, with their type: the file under
/// `components/` and the section of a vehicle that holds them are named the same.
const COMPONENT_KINDS: &[(&str, ItemType)] = &[
    ("chassis", ItemType::Chassis),
    ("engines", ItemType::Engine),
    ("fuelTanks", ItemType::FuelTank),
    ("radios", ItemType::Radio),
    ("turrets", ItemType::Turret),
    ("guns", ItemType::Gun),
];

/// The tags of an `<unlocks>` entry and the type of item each unlocks, `_itemTypeNameMap`.
const UNLOCK_TAGS: &[(&str, ItemType)] = &[
    ("vehicle", ItemType::Vehicle),
    ("chassis", ItemType::Chassis),
    ("turret", ItemType::Turret),
    ("gun", ItemType::Gun),
    ("engine", ItemType::Engine),
    ("fuelTank", ItemType::FuelTank),
    ("radio", ItemType::Radio),
];

/// The turret positions a vehicle's hull has at most, which bounds the `turrets<n>`
/// sections read. Our choice.
const MAX_TURRETS: usize = 8;


/// The tech tree of every nation: the research table of each vehicle and the vehicles
/// that start the trees.
#[derive(Debug, Default)]
pub struct TechTree {
    /// The research table of each vehicle defined, by its descriptor.
    vehicles: HashMap<IntCompactDescr, TreeVehicle>,
    /// The vehicles that start the nations' trees.
    roots: Vec<IntCompactDescr>,
}

/// What a vehicle lets an account research, and what comes with it.
#[derive(Debug, Clone)]
pub struct TreeVehicle {
    /// The items its research unlocks, in the client's order: a research names its index.
    unlock_defs: Vec<UnlockDef>,
    /// The modules that come unlocked with it, its default ones (`autounlockedItems`).
    stock_modules: Vec<IntCompactDescr>,
}

/// An item a vehicle's research unlocks.
#[derive(Debug, Clone)]
pub struct UnlockDef {
    /// What it costs, in experience.
    xp_cost: i64,
    /// The item unlocked: a vehicle or a module.
    item: IntCompactDescr,
    /// The items that must be unlocked first, all the way up the chain of those that
    /// are themselves unlocked by research.
    required: Vec<IntCompactDescr>,
}

/// An unlock as a definition lists it, before the required items are completed.
struct RawUnlock {
    /// What it costs, in experience.
    xp_cost: i64,
    /// The item unlocked.
    item: IntCompactDescr,
    /// The items that directly unlock it.
    required: Vec<IntCompactDescr>,
}

/// The ids of a nation's components, by kind and name, and its shared turrets.
struct ComponentIds {
    /// The id of each module, by the kind of components and the module's name.
    ids: HashMap<&'static str, HashMap<String, u16>>,
    /// The nation's `components/turrets.xml`, whose shared turrets list their guns.
    turrets: Box<Element>,
}

/// Reads the research a vehicle's definition lists.
struct VehicleReader<'a> {
    /// The vehicle's nation.
    nation: u8,
    /// The vehicle's name, for errors.
    name: &'a str,
    /// The ids of the nation's vehicles, by name.
    vehicle_ids: &'a HashMap<String, u16>,
    /// The ids of the nation's components.
    component_ids: &'a ComponentIds,
}

impl TechTree {

    /// Read the research of every vehicle of every nation, and the vehicles that start
    /// the trees. A vehicle that can't be read is left out, with a warning.
    pub fn load(fs: &ResFilesystem) -> io::Result<Self> {

        let mut tree = Self::default();

        for (nation, nation_name) in NATIONS.iter().enumerate() {
            tree.load_nation(fs, nation as u8, nation_name)?;
        }

        tree.roots.sort_by_key(|root| root.to_int());

        Ok(tree)

    }

    /// The vehicles that start the nations' trees: those with no parent.
    pub fn roots(&self) -> &[IntCompactDescr] {
        &self.roots
    }

    /// A vehicle's research table, if it is defined.
    pub fn vehicle(&self, vehicle: IntCompactDescr) -> Option<&TreeVehicle> {
        self.vehicles.get(&vehicle)
    }

    /// What every account starts with unlocked: the vehicles that start the trees, and
    /// their default modules.
    pub fn initial_unlocks(&self) -> impl Iterator<Item = IntCompactDescr> + '_ {
        self.roots.iter().flat_map(|&root| {
            let stock_modules = self.vehicle(root).map(TreeVehicle::stock_modules).unwrap_or_default();
            std::iter::once(root).chain(stock_modules.iter().copied())
        })
    }

    fn load_nation(&mut self, fs: &ResFilesystem, nation: u8, nation_name: &str) -> io::Result<()> {

        // Every vehicle of the nation, by name: one can unlock another of a directory
        // that defines others.
        let dirs = item_defs::vehicle_dirs(fs, nation_name);
        let mut vehicle_ids = HashMap::new();
        let mut vehicles = Vec::new();
        for dir in &dirs {
            let list = item_defs::read_xml(fs, &format!("{dir}/list.xml"))?;
            for (name, entry) in list.iter_child_elements() {
                if let Some(id) = entry.get_child_integer("id") {
                    vehicle_ids.insert(name.to_string(), id as u16);
                    vehicles.push((dir.clone(), name.to_string()));
                }
            }
        }

        for dir in &dirs {

            let component_ids = ComponentIds::load(fs, dir)?;

            for (_, name) in vehicles.iter().filter(|(vehicle_dir, _)| vehicle_dir == dir) {

                let reader = VehicleReader {
                    nation,
                    name,
                    vehicle_ids: &vehicle_ids,
                    component_ids: &component_ids,
                };
                let vehicle = item_defs::read_xml(fs, &format!("{dir}/{name}.xml"))
                    .and_then(|vehicle| reader.read(&vehicle));

                match vehicle {
                    Ok(vehicle) => {
                        let descr = IntCompactDescr {
                            item_type: ItemType::Vehicle,
                            nation,
                            id: vehicle_ids[name.as_str()],
                        };
                        self.vehicles.insert(descr, vehicle);
                    }
                    Err(e) => warn!(nation = nation_name, vehicle = name, "Failed to read the research of a vehicle: {e}"),
                }

            }

        }

        self.load_roots(fs, nation, nation_name, &vehicle_ids)

    }

    /// Find the vehicles starting the nation's tree: its nodes that no other node leads to.
    fn load_roots(&mut self, fs: &ResFilesystem, nation: u8, nation_name: &str, vehicle_ids: &HashMap<String, u16>) -> io::Result<()> {

        let path = format!("gui/flash/techtree/{nation_name}-tree.xml");
        if fs.stat(&path).is_err() {
            return Ok(());
        }

        let tree = item_defs::read_xml(fs, &path)?;
        let nodes = tree.get_child_element("nodes")
            .into_iter()
            .flat_map(Element::iter_child_elements)
            .collect::<Vec<_>>();

        // A line to a node is an empty name, not an element.
        let led_to = nodes.iter()
            .flat_map(|(_, node)| node.get_child_element("lines"))
            .flat_map(Element::iter_children_all)
            .map(|(child, _)| child.as_str())
            .collect::<HashSet<_>>();

        for (name, _) in nodes {
            if let (false, Some(&id)) = (led_to.contains(name), vehicle_ids.get(name)) {
                self.roots.push(IntCompactDescr {
                    item_type: ItemType::Vehicle,
                    nation,
                    id,
                });
            }
        }

        Ok(())

    }

}

impl TreeVehicle {

    /// The item at this index of its research, as the client numbers them.
    pub fn unlock_def(&self, index: usize) -> Option<&UnlockDef> {
        self.unlock_defs.get(index)
    }

    /// The modules that come unlocked with it.
    pub fn stock_modules(&self) -> &[IntCompactDescr] {
        &self.stock_modules
    }

    /// The vehicles its research unlocks, the next ones of the tree.
    pub fn next_vehicles(&self) -> impl Iterator<Item = IntCompactDescr> + '_ {
        self.unlock_defs.iter()
            .map(UnlockDef::item)
            .filter(|item| item.item_type == ItemType::Vehicle)
    }

}

impl UnlockDef {

    /// What it costs, in experience.
    pub fn xp_cost(&self) -> i64 {
        self.xp_cost
    }

    /// The item it unlocks.
    pub fn item(&self) -> IntCompactDescr {
        self.item
    }

    /// The items that must be unlocked before it.
    pub fn required(&self) -> &[IntCompactDescr] {
        &self.required
    }

}

impl ComponentIds {

    /// The ids of the components defined in this directory of a nation's vehicles.
    fn load(fs: &ResFilesystem, dir: &str) -> io::Result<Self> {

        let mut ids = HashMap::new();
        for &(kind, _) in COMPONENT_KINDS {
            let components = item_defs::read_xml(fs, &format!("{dir}/components/{kind}.xml"))?;
            let kind_ids = components.get_child_element("ids").into_iter()
                .flat_map(|ids| ids.iter_children_all())
                .filter_map(|(name, id)| Some((name.clone(), id.as_integer()? as u16)))
                .collect();
            ids.insert(kind, kind_ids);
        }

        Ok(Self {
            ids,
            turrets: item_defs::read_xml(fs, &format!("{dir}/components/turrets.xml"))?,
        })

    }

    /// The first gun of a turret the vehicle doesn't list the guns of: its shared one's.
    fn shared_default_gun(&self, turret_name: &str) -> Option<&str> {
        self.turrets.get_child_element("shared")?
            .get_child_element(turret_name)?
            .get_child_element("guns")?
            .iter_child_elements()
            .next()
            .map(|(gun_name, _)| gun_name)
    }

}

impl<'a> VehicleReader<'a> {

    /// The research of the vehicle, from its definition.
    fn read(&self, vehicle: &Element) -> io::Result<TreeVehicle> {

        let mut raw_unlocks = Vec::new();
        self.read_unlocks(vehicle, &[], &mut raw_unlocks)?;

        for &(section, item_type) in MODULE_SECTIONS {
            for (module_name, module) in vehicle.get_child_element(section).into_iter().flat_map(Element::iter_child_elements) {
                let module_descr = self.module(section, item_type, module_name)?;
                self.read_unlocks(module, &[module_descr], &mut raw_unlocks)?;
            }
        }

        for position in 0..MAX_TURRETS {
            let Some(turrets) = vehicle.get_child_element(&format!("turrets{position}")) else { break };
            for (turret_name, turret) in turrets.iter_child_elements() {
                self.read_turret_unlocks(turret_name, turret, &mut raw_unlocks)?;
            }
        }

        Ok(TreeVehicle {
            unlock_defs: complete_required(raw_unlocks),
            stock_modules: self.read_stock_modules(vehicle)?,
        })

    }

    /// The unlocks of a turret, those of its guns first, as the client reads them.
    fn read_turret_unlocks(&self, turret_name: &str, turret: &Element, raw_unlocks: &mut Vec<RawUnlock>) -> io::Result<()> {

        let turret_descr = self.module("turrets", ItemType::Turret, turret_name)?;

        for section in ["guns", "secondaryGuns"] {
            for (gun_name, gun) in turret.get_child_element(section).into_iter().flat_map(Element::iter_child_elements) {

                let gun_descr = self.module("guns", ItemType::Gun, gun_name)?;

                // A shared gun's unlocks need its turret too.
                let shared = gun.value.as_string().map(str::trim) == Some("shared");
                if shared {
                    self.read_unlocks(gun, &[gun_descr, turret_descr], raw_unlocks)?;
                } else {
                    self.read_unlocks(gun, &[gun_descr], raw_unlocks)?;
                }

            }
        }

        self.read_unlocks(turret, &[turret_descr], raw_unlocks)

    }

    /// Add the entries of the `<unlocks>` section of a vehicle or a module, `required`
    /// being the module's descriptor, or none for a vehicle's.
    fn read_unlocks(&self, section: &Element, required: &[IntCompactDescr], raw_unlocks: &mut Vec<RawUnlock>) -> io::Result<()> {

        // An entry without a cost, which is then free, is only a name.
        for (tag, entry) in section.get_child_element("unlocks").into_iter().flat_map(Element::iter_children_all) {

            let item_type = UNLOCK_TAGS.iter()
                .find(|(unlock_tag, _)| unlock_tag == tag)
                .map(|&(_, item_type)| item_type)
                .ok_or_else(|| item_defs::invalid(format!("{}: unknown unlock type {tag}", self.name)))?;
            let item_name = entry.as_element().map_or_else(|| entry.as_string(), |element| element.value.as_string())
                .map(str::trim)
                .ok_or_else(|| item_defs::invalid(format!("{}: unlock {tag} has no name", self.name)))?;

            let item = match item_type {
                ItemType::Vehicle => self.vehicle_ids.get(item_name)
                    .map(|&id| IntCompactDescr { item_type, nation: self.nation, id })
                    .ok_or_else(|| item_defs::invalid(format!("{}: no vehicle {item_name} to unlock", self.name)))?,
                _ => self.module(Self::component_kind(item_type), item_type, item_name)?,
            };

            raw_unlocks.push(RawUnlock {
                xp_cost: entry.as_element().and_then(|element| element.get_child_integer("cost")).unwrap_or(0),
                item,
                required: required.to_vec(),
            });

        }

        Ok(())

    }

    /// The default modules of the vehicle, its first of each kind and of each turret
    /// position, with that turret's first gun: `__collectDefaultUnlocks`.
    fn read_stock_modules(&self, vehicle: &Element) -> io::Result<Vec<IntCompactDescr>> {

        let mut stock_modules = Vec::new();

        for &(section, item_type) in MODULE_SECTIONS {
            let first = first_child_name(vehicle, section)
                .ok_or_else(|| item_defs::invalid(format!("{} has no {section}", self.name)))?;
            stock_modules.push(self.module(section, item_type, first)?);
        }

        for position in 0..MAX_TURRETS {

            let turrets_section = format!("turrets{position}");
            let Some(turret_name) = first_child_name(vehicle, &turrets_section) else { break };
            stock_modules.push(self.module("turrets", ItemType::Turret, turret_name)?);

            let gun_name = vehicle.get_child_element(&turrets_section)
                .and_then(|turrets| turrets.get_child_element(turret_name))
                .and_then(|turret| first_child_name(turret, "guns"))
                .or_else(|| self.component_ids.shared_default_gun(turret_name))
                .ok_or_else(|| item_defs::invalid(format!("{} has no gun in turret {turret_name}", self.name)))?;
            stock_modules.push(self.module("guns", ItemType::Gun, gun_name)?);

        }

        Ok(stock_modules)

    }

    /// The descriptor of the module of this kind of components and this name.
    fn module(&self, kind: &str, item_type: ItemType, name: &str) -> io::Result<IntCompactDescr> {
        self.component_ids.ids.get(kind)
            .and_then(|ids| ids.get(name))
            .map(|&id| IntCompactDescr { item_type, nation: self.nation, id })
            .ok_or_else(|| item_defs::invalid(format!("{}: no {kind} component {name}", self.name)))
    }

    /// The kind of components of modules of this type.
    fn component_kind(item_type: ItemType) -> &'static str {
        COMPONENT_KINDS.iter()
            .find(|(_, kind_type)| *kind_type == item_type)
            .map_or("", |&(kind, _)| kind)
    }

}

/// The name of the first child of a section's subsection, whether it is an element or
/// only a value, as `shared` modules are.
fn first_child_name<'a>(section: &'a Element, name: &str) -> Option<&'a str> {
    section.get_child_element(name)?
        .iter_children_all()
        .next()
        .map(|(child_name, _)| child_name.as_str())
}

/// Complete the unlocks' required items as `__convertAndValidateUnlocksDescrs` does: an
/// item is required what any entry unlocking it requires, and what that requires in
/// turn.
fn complete_required(raw_unlocks: Vec<RawUnlock>) -> Vec<UnlockDef> {

    let mut direct = HashMap::<i64, BTreeSet<i64>>::new();
    for unlock in &raw_unlocks {
        direct.entry(unlock.item.to_int())
            .or_default()
            .extend(unlock.required.iter().map(|required| required.to_int()));
    }

    raw_unlocks.iter()
        .map(|unlock| {

            let mut required = direct[&unlock.item.to_int()].clone();
            let mut pending = required.iter().copied().collect::<Vec<_>>();
            while let Some(descr) = pending.pop() {
                for &next in direct.get(&descr).into_iter().flatten() {
                    if required.insert(next) {
                        pending.push(next);
                    }
                }
            }

            UnlockDef {
                xp_cost: unlock.xp_cost,
                item: unlock.item,
                required: required.into_iter().filter_map(IntCompactDescr::from_int).collect(),
            }

        })
        .collect()

}


#[cfg(test)]
mod tests {

    use super::*;

    /// With the game's `res` directory in `WGT_RES_PATH`: every nation's tree starts
    /// somewhere, and the German one with a vehicle that unlocks a next vehicle through
    /// its modules, each of which its own research unlocks.
    #[test]
    fn real_trees() {

        let Ok(res) = std::env::var("WGT_RES_PATH") else { return };
        let fs = ResFilesystem::new(res).unwrap();
        let tree = TechTree::load(&fs).unwrap();

        assert!(tree.roots().len() >= NATIONS.len());
        for nation in 0..NATIONS.len() as u8 {
            assert!(tree.roots().iter().any(|root| root.nation == nation), "no root for nation {nation}");
        }
        for root in tree.roots() {
            let root = tree.vehicle(*root).expect("a root that is defined");
            assert!(root.stock_modules().len() >= 6);
        }

        let germany = NATIONS.iter().position(|nation| *nation == "germany").unwrap() as u8;
        let first_german = tree.roots().iter()
            .copied()
            .find(|root| root.nation == germany)
            .and_then(|root| tree.vehicle(root))
            .expect("a German root");

        let unlock_defs = (0..).map_while(|index| first_german.unlock_def(index)).collect::<Vec<_>>();
        let next_vehicle = unlock_defs.iter()
            .find(|unlock| unlock.item().item_type == ItemType::Vehicle)
            .expect("a next vehicle");
        assert!(!next_vehicle.required().is_empty());
        for required in next_vehicle.required() {
            let researchable = unlock_defs.iter().any(|unlock| unlock.item() == *required);
            assert!(researchable || first_german.stock_modules().contains(required), "{required:?} is neither researchable nor stock");
        }

    }

}
