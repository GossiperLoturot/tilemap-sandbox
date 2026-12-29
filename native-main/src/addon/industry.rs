use glam::*;
use native_core as core;

use crate::types;

pub const INPUT: u16 = types::InventorySlot::INPUT as u16;
pub const PROCESSING: u16 = types::InventorySlot::PROCESSING as u16;
pub const OUTPUT: u16 = types::InventorySlot::OUTPUT as u16;

#[derive(Clone)]
pub struct ProcessInfo {
    pub score: u32,
    pub machine: Option<u16>,
    pub ticks: u32,
    pub take: Vec<core::dataflow::ItemStack>,
    pub give: Vec<core::dataflow::ItemStack>,
}

pub struct AutomationInfo {
    pub inventory_archetype_id: u16,
    pub role: String,
    pub belt: bool,
    pub item_id: u16,
    pub input: bool,
    pub output: bool,
    pub process: Option<ProcessInfo>,
    pub max_variety: u32,
    pub max_stack: u32,
    pub rate: u32,
}

impl AutomationInfo {
    // UI roles are stable even for machines with only an output inventory.
    pub fn inventory_roles(&self) -> &'static [u16] {
        match &self.process {
            None => &[INPUT],
            Some(recipe) if recipe.take.is_empty() => &[OUTPUT],
            Some(_) => &[INPUT, PROCESSING, OUTPUT],
        }
    }

    pub fn inventory(&self, flow: &core::dataflow::Dataflow, id: core::dataflow::BlockId, role: u16) -> Option<core::dataflow::InventoryId> {
        let slot = self.inventory_roles().iter().position(|&r| r == role)?;
        flow.get_block_inventory(id, slot as u16)
    }

    pub fn accepts_item(&self, item_id: u16) -> bool {
        self.process
            .as_ref()
            .is_none_or(|recipe| recipe.take.iter().any(|item| item.archetype_id == item_id))
    }

    pub fn is_valid(&self, size: IVec2) -> bool {
        if self.belt
            && (size != IVec2::ONE || !self.input || !self.output || self.process.is_some())
        {
            return false;
        }
        if self.rate == 0 || self.max_stack == 0 || self.max_variety == 0 {
            return false;
        }
        let Some(recipe) = &self.process else {
            return true;
        };
        recipe.take.len() + recipe.give.len() <= self.max_variety as usize
            && recipe
                .take
                .iter()
                .chain(&recipe.give)
                .all(|item| item.amount <= self.max_stack)
    }
}

// resource

#[derive(Default)]
pub struct AutomationState {
    pub last_sent: i64,
    pub elapsed: u32,
    pub stop_requested: bool,
}

pub struct AutomationResource {
    craft_limit: u32,
    ticks_per_cell: u32,
    catalog: Vec<(u16, String)>,
    definitions: ahash::AHashMap<u16, AutomationInfo>,
    states: ahash::AHashMap<core::dataflow::BlockId, AutomationState>,
    item_priorities: Vec<usize>,
    recipes: Vec<ProcessInfo>,
    net: LogisticsState,
}

impl core::dataflow::Resource for AutomationResource {}

impl AutomationResource {
    pub fn new(
        craft_limit: u32,
        ticks_per_cell: u32,
        catalog: Vec<(u16, String)>,
        definitions: ahash::AHashMap<u16, AutomationInfo>,
        item_priorities: Vec<usize>,
        recipes: Vec<ProcessInfo>,
    ) -> Self {
        Self {
            craft_limit,
            ticks_per_cell,
            catalog,
            definitions,
            item_priorities,
            recipes,
            net: LogisticsState::default(),
            states: ahash::AHashMap::new(),
        }
    }

    pub fn craft_limit(&self) -> u32 {
        self.craft_limit
    }

    pub fn ticks_per_cell(&self) -> u32 {
        self.ticks_per_cell
    }

    pub fn catalog(&self) -> &[(u16, String)] {
        &self.catalog
    }

    pub fn definitions(&self) -> &ahash::AHashMap<u16, AutomationInfo> {
        &self.definitions
    }

    pub fn definition(&self, kind: u16) -> Option<&AutomationInfo> {
        self.definitions.get(&kind)
    }

    pub fn item_priorities(&self) -> &[usize] {
        &self.item_priorities
    }

    pub fn recipes(&self) -> &[ProcessInfo] {
        &self.recipes
    }

    pub fn states(&self) -> &ahash::AHashMap<core::dataflow::BlockId, AutomationState> {
        &self.states
    }

    pub fn state_mut(&mut self, id: core::dataflow::BlockId) -> Option<&mut AutomationState> {
        self.states.get_mut(&id)
    }

    pub fn definition_and_state_mut(
        &mut self,
        kind: u16,
        id: core::dataflow::BlockId,
    ) -> Option<(&AutomationInfo, &mut AutomationState)> {
        let info = self.definitions.get(&kind)?;
        let state = self.states.get_mut(&id)?;
        Some((info, state))
    }

    pub fn net(&self) -> &LogisticsState {
        &self.net
    }

    pub fn net_mut(&mut self) -> &mut LogisticsState {
        &mut self.net
    }

    #[cfg(test)]
    pub fn definitions_mut(&mut self) -> &mut ahash::AHashMap<u16, AutomationInfo> {
        &mut self.definitions
    }

    #[cfg(test)]
    pub fn recipes_mut(&mut self) -> &mut Vec<ProcessInfo> {
        &mut self.recipes
    }
}

// event handler

pub struct AutomationEventHandler;

impl core::dataflow::EventHandler<core::dataflow::BlockId> for AutomationEventHandler {
    fn on_insert(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        let ids = [info.inventory_archetype_id; 3];
        flow.insert_inventories(
            core::dataflow::InventoryOwner::Block(id),
            &ids[..info.inventory_roles().len()],
        )
        .unwrap();
        resource.states.insert(id, AutomationState::default());
    }

    fn on_remove(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        cell.borrow_mut().unwrap().states.remove(&id);
    }
}

#[derive(Default)]
pub struct LogisticsState {
    edges: Vec<Edge>,
    serial: i64,
}

impl LogisticsState {
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn edges_mut(&mut self) -> &mut [Edge] {
        &mut self.edges
    }

    pub fn push_edge(
        &mut self,
        from: core::dataflow::BlockId,
        to: core::dataflow::BlockId,
        path: Vec<IVec2>,
        cost: core::dataflow::ItemStack,
        duration: u32,
    ) -> i64 {
        self.serial += 1;
        let id = self.serial;
        self.edges.push(Edge {
            from,
            to,
            path,
            cost,
            duration,
            left: 0,
            waiting: 0,
            cargo: None,
            id,
        });
        id
    }

    pub fn remove_edge(&mut self, index: usize) -> Edge {
        self.edges.remove(index)
    }

    pub fn remove_edges_for_block(&mut self, id: core::dataflow::BlockId) {
        self.edges.retain(|e| e.from != id && e.to != id);
    }
}

pub struct Edge {
    pub from: core::dataflow::BlockId,
    pub to: core::dataflow::BlockId,
    pub id: i64,
    pub path: Vec<IVec2>,
    pub cost: core::dataflow::ItemStack,
    pub duration: u32,
    pub left: u32,
    pub waiting: u64,
    pub cargo: Option<core::dataflow::ItemStack>,
}

impl Edge {
    pub fn refund(&self) -> impl Iterator<Item = core::dataflow::ItemStack> {
        std::iter::once(self.cost).chain(self.cargo)
    }
}

pub fn find_equipment(flow: &core::dataflow::Dataflow, coord: IVec2) -> Result<core::dataflow::BlockId, &'static str> {
    let id = *flow
        .find_block_with_point(coord)
        .ok_or("Equipment not found")?;
    flow.find_resources::<AutomationResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .states
        .contains_key(&id)
        .then_some(id)
        .ok_or("Not equipment")
}
