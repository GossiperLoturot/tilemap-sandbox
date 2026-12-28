use ahash::AHashMap;
use native_core::{IVec2, dataflow::*};
pub(super) const INPUT: u16 = crate::types::InventorySlot::INPUT as u16;
pub(super) const PROCESSING: u16 = crate::types::InventorySlot::PROCESSING as u16;
pub(super) const OUTPUT: u16 = crate::types::InventorySlot::OUTPUT as u16;
#[derive(Clone)]
pub(super) struct ProcessInfo {
    pub(super) score: u32,
    pub(super) machine: Option<u16>,
    pub(super) ticks: u32,
    pub(super) take: Vec<ItemStack>,
    pub(super) give: Vec<ItemStack>,
}

pub(super) struct AutomationInfo {
    pub(super) inventory_archetype_id: u16,
    pub(super) role: String,
    pub(super) belt: bool,
    pub(super) item_id: u16,
    pub(super) input: bool,
    pub(super) output: bool,
    pub(super) process: Option<ProcessInfo>,
    pub(super) max_variety: u32,
    pub(super) max_stack: u32,
    pub(super) rate: u32,
}

impl AutomationInfo {
    // UI roles are stable even for machines with only an output inventory.
    pub(super) fn inventory_roles(&self) -> &'static [u16] {
        match &self.process {
            None => &[INPUT],
            Some(recipe) if recipe.take.is_empty() => &[OUTPUT],
            Some(_) => &[INPUT, PROCESSING, OUTPUT],
        }
    }

    pub(super) fn inventory(&self, flow: &Dataflow, id: BlockId, role: u16) -> Option<InventoryId> {
        let slot = self.inventory_roles().iter().position(|&r| r == role)?;
        flow.get_block_inventory(id, slot as u16)
    }

    pub(super) fn accepts_item(&self, item_id: u16) -> bool {
        self.process
            .as_ref()
            .is_none_or(|recipe| recipe.take.iter().any(|item| item.archetype_id == item_id))
    }

    pub(super) fn is_valid(&self, size: IVec2) -> bool {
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
pub(super) struct AutomationState {
    pub(super) last_sent: i64,
    pub(super) elapsed: u32,
    pub(super) stop_requested: bool,
}

pub(super) struct AutomationResource {
    pub(super) craft_limit: u32,
    pub(super) ticks_per_cell: u32,
    pub(super) catalog: Vec<(u16, String)>,
    pub(super) definitions: AHashMap<u16, AutomationInfo>,
    pub(super) states: AHashMap<BlockId, AutomationState>,
    pub(super) item_priorities: Vec<usize>,
    pub(super) recipes: Vec<ProcessInfo>,
    pub(super) net: LogisticsState,
}

impl Resource for AutomationResource {}

impl AutomationResource {
    pub(super) fn new(
        catalog: Vec<(u16, String)>,
        definitions: AHashMap<u16, AutomationInfo>,
        item_priorities: Vec<usize>,
        recipes: Vec<ProcessInfo>,
    ) -> Self {
        Self {
            craft_limit: 100,
            ticks_per_cell: 4,
            catalog,
            definitions,
            item_priorities,
            recipes,
            net: LogisticsState::default(),
            states: AHashMap::new(),
        }
    }
}

// event handler

pub(super) struct AutomationEventHandler;

impl EventHandler<BlockId> for AutomationEventHandler {
    fn on_insert(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        let ids = [info.inventory_archetype_id; 3];
        flow.insert_inventories(
            InventoryOwner::Block(id),
            &ids[..info.inventory_roles().len()],
        )
        .unwrap();
        resource.states.insert(id, AutomationState::default());
    }

    fn on_remove(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        cell.borrow_mut().unwrap().states.remove(&id);
    }
}

#[derive(Default)]
pub(super) struct LogisticsState {
    pub(super) edges: Vec<Edge>,
    pub(super) serial: i64,
}
pub(super) struct Edge {
    pub(super) from: BlockId,
    pub(super) to: BlockId,
    pub(super) id: i64,
    pub(super) path: Vec<IVec2>,
    pub(super) cost: ItemStack,
    pub(super) duration: u32,
    pub(super) left: u32,
    pub(super) waiting: u64,
    pub(super) cargo: Option<ItemStack>,
}
impl Edge {
    pub(super) fn refund(&self) -> impl Iterator<Item = ItemStack> {
        std::iter::once(self.cost).chain(self.cargo)
    }
}
pub(crate) fn find_equipment(flow: &Dataflow, coord: IVec2) -> Result<BlockId, &'static str> {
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
