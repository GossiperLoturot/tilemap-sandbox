use glam::*;
use native_core as core;

use crate::addon::{CommandError, inventory, item_entity, logistics};

type Outcome = Result<(), CommandError>;

pub const INPUT: u16 = 0;
pub const PROCESSING: u16 = 1;
pub const OUTPUT: u16 = 2;

pub struct CatalogEntry {
    pub id: u16,
    pub item_id: u16,
    pub title: String,
    pub size: IVec2,
    pub role: String,
    pub belt: bool,
    pub input: bool,
    pub output: bool,
}

pub struct Inspection {
    pub kind: u16,
    pub enabled: bool,
    pub status: &'static str,
    pub elapsed: u32,
    pub ticks: u32,
    pub slots: Vec<(u16, Vec<core::dataflow::ItemStack>)>,
}

#[derive(Clone)]
pub struct ProcessInfo {
    pub ticks: u32,
    pub take: Vec<core::dataflow::ItemStack>,
    pub give: Vec<core::dataflow::ItemStack>,
}

pub struct EquipmentInfo {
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

impl EquipmentInfo {
    // UI roles are stable even for machines with only an output inventory.
    pub fn inventory_roles(&self) -> &'static [u16] {
        match &self.process {
            None => &[INPUT],
            Some(recipe) if recipe.take.is_empty() => &[OUTPUT],
            Some(_) => &[INPUT, PROCESSING, OUTPUT],
        }
    }

    pub fn inventory(
        &self,
        flow: &core::dataflow::Dataflow,
        id: core::dataflow::BlockId,
        role: u16,
    ) -> Option<core::dataflow::InventoryId> {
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

#[derive(Default)]
pub struct EquipmentState {
    pub elapsed: u32,
    pub stop_requested: bool,
}

pub struct EquipmentResource {
    catalog: Vec<(u16, String)>,
    definitions: ahash::AHashMap<u16, EquipmentInfo>,
    states: ahash::AHashMap<core::dataflow::BlockId, EquipmentState>,
}

impl core::dataflow::Resource for EquipmentResource {}

impl EquipmentResource {
    pub fn new(
        catalog: Vec<(u16, String)>,
        definitions: ahash::AHashMap<u16, EquipmentInfo>,
    ) -> Self {
        Self {
            catalog,
            definitions,
            states: ahash::AHashMap::new(),
        }
    }

    pub fn catalog(&self) -> &[(u16, String)] {
        &self.catalog
    }

    pub fn definitions(&self) -> &ahash::AHashMap<u16, EquipmentInfo> {
        &self.definitions
    }

    pub fn definition(&self, kind: u16) -> Option<&EquipmentInfo> {
        self.definitions.get(&kind)
    }

    pub fn states(&self) -> &ahash::AHashMap<core::dataflow::BlockId, EquipmentState> {
        &self.states
    }

    pub fn definition_and_state_mut(
        &mut self,
        kind: u16,
        id: core::dataflow::BlockId,
    ) -> Option<(&EquipmentInfo, &mut EquipmentState)> {
        let info = self.definitions.get(&kind)?;
        let state = self.states.get_mut(&id)?;
        Some((info, state))
    }
}

pub struct EquipmentEventHandler;

impl core::dataflow::EventHandler<core::dataflow::BlockId> for EquipmentEventHandler {
    fn on_insert(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::BlockId) {
        let cell = flow.find_resources::<EquipmentResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        let ids = [info.inventory_archetype_id; 3];
        flow.insert_inventories(
            core::dataflow::InventoryOwner::Block(id),
            &ids[..info.inventory_roles().len()],
        )
        .unwrap();
        resource.states.insert(id, EquipmentState::default());
    }

    fn on_remove(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::BlockId) {
        let cell = flow.find_resources::<EquipmentResource>().unwrap();
        cell.borrow_mut().unwrap().states.remove(&id);
        if let Ok(log_cell) = flow.find_resources::<logistics::LogisticsResource>() {
            log_cell.borrow_mut().unwrap().remove_block(id);
        }
    }
}

pub fn find_equipment(
    flow: &core::dataflow::Dataflow,
    coord: IVec2,
) -> Result<core::dataflow::BlockId, &'static str> {
    let id = *flow
        .find_block_with_point(coord)
        .ok_or("Equipment not found")?;
    flow.find_resources::<EquipmentResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .states
        .contains_key(&id)
        .then_some(id)
        .ok_or("Not equipment")
}

pub fn catalog(flow: &core::dataflow::Dataflow) -> Vec<CatalogEntry> {
    let cell = flow.find_resources::<EquipmentResource>().unwrap();
    let resource = cell.borrow().unwrap();

    resource
        .catalog()
        .iter()
        .map(|(id, name)| {
            let info = &resource.definitions()[id];
            let size = flow.get_block_archetype(*id).unwrap().size;
            CatalogEntry {
                id: *id,
                item_id: info.item_id,
                title: name.clone(),
                size,
                role: info.role.clone(),
                belt: info.belt,
                input: info.input,
                output: info.output,
            }
        })
        .collect()
}

pub fn can_place(flow: &core::dataflow::Dataflow, kind: u16, coord: IVec2) -> bool {
    placement_item(flow, kind, coord).is_ok()
}

fn placement_item(
    flow: &core::dataflow::Dataflow,
    kind: u16,
    coord: IVec2,
) -> Result<(core::dataflow::InventoryId, core::dataflow::ItemStack), CommandError> {
    let block = flow
        .get_block_archetype(kind)
        .map_err(|_| "Not equipment")?;
    let cell = flow
        .find_resources::<EquipmentResource>()
        .map_err(|_| "Not equipment")?;
    let resource = cell.borrow().map_err(|_| "Not equipment")?;
    let info = resource.definition(kind).ok_or("Not equipment")?;
    if info.belt {
        return Err("Select both line endpoints".into());
    }
    if flow
        .find_block_with_rect(block.rect(coord))
        .next()
        .is_some()
        || block.collision_rect(coord).is_some_and(|area| {
            flow.find_entity_with_collision_rect(area).any(|id| {
                flow.get_entity(*id)
                    .ok()
                    .and_then(|entity| {
                        flow.get_entity_archetype(entity.archetype_id)
                            .ok()?
                            .collision_rect(entity.coord)
                    })
                    .is_some_and(|body| {
                        area.min.cmplt(body.max).all() && body.min.cmplt(area.max).all()
                    })
            })
        })
    {
        return Err("Cannot place equipment here".into());
    }
    let bag = inventory::global(flow).ok_or("Shared inventory not found")?;
    if flow.get_item_amount(bag, info.item_id).unwrap_or(0) == 0 {
        return Err(CommandError::MissingItems("Equipment item required"));
    }
    Ok((
        bag,
        core::dataflow::ItemStack {
            archetype_id: info.item_id,
            amount: 1,
        },
    ))
}

pub fn place(flow: &mut core::dataflow::Dataflow, kind: u16, coord: IVec2) -> Outcome {
    let (bag, item) = placement_item(flow, kind, coord)?;
    flow.remove_item(bag, item)
        .map_err(|_| "Equipment item required")?;
    let Ok(_) = flow.insert_block(core::dataflow::Block {
        coord,
        archetype_id: kind,
        ..Default::default()
    }) else {
        flow.insert_item(bag, item)
            .expect("restore equipment after failed placement");
        return Err("Cannot place equipment".into());
    };
    Ok(())
}

pub fn remove(flow: &mut core::dataflow::Dataflow, coord: IVec2) -> Outcome {
    let id = find_equipment(flow, coord).map_err(CommandError::NotFound)?;
    let cell = flow
        .find_resources::<EquipmentResource>()
        .map_err(|_| "Equipment not found")?;
    let block = flow.get_block(id).map_err(|_| "Equipment not found")?;
    let size = flow
        .get_block_archetype(block.archetype_id)
        .map_err(|_| "Equipment not found")?
        .size;
    let center = block.coord.as_vec2() + size.as_vec2() * 0.5;
    let r = cell.borrow().map_err(|_| "Cannot remove equipment")?;
    let info = &r.definitions[&block.archetype_id];
    let mut items = vec![core::dataflow::ItemStack {
        archetype_id: info.item_id,
        amount: 1,
    }];
    for &role in info.inventory_roles() {
        let inventory_id = info
            .inventory(flow, id, role)
            .ok_or("Inventory not found")?;
        items.extend_from_slice(
            &flow
                .get_inventory(inventory_id)
                .map_err(|_| "Cannot read inventory")?
                .stacks,
        );
    }

    let refunds = flow
        .find_resources::<logistics::LogisticsResource>()
        .map_err(|_| "Cannot remove equipment")?
        .borrow()
        .map_err(|_| "Cannot remove equipment")?
        .refund_for_block(id);
    items.extend(refunds);
    drop(r);
    // Reserve every drop before deleting the block and its inventories.
    let mut drops = Vec::with_capacity(items.len());
    let result = (|| {
        for item in items {
            let drop_coord = if drops.is_empty() {
                center
            } else {
                let angle = (drops.len() % 8) as f32 * std::f32::consts::FRAC_PI_4;
                center + Vec2::from_angle(angle) * 0.24
            };
            drops.push(
                item_entity::ItemEntitySystem::spawn(flow, drop_coord, item)
                    .map_err(|_| "Failed to spawn item")?,
            );
        }
        flow.remove_block(id)
            .map_err(|_| "Cannot remove equipment")?;
        Ok(())
    })();
    if result.is_err() {
        for &drop in &drops {
            flow.remove_entity(drop)
                .expect("discard drop for equipment that was not removed");
        }
    }
    if result.is_ok() {
        for drop in drops {
            item_entity::recover(flow, drop);
        }
    }
    result
}

pub fn enable(flow: &mut core::dataflow::Dataflow, coord: IVec2, enabled: bool) -> Outcome {
    let id = find_equipment(flow, coord).map_err(CommandError::NotFound)?;
    let cell = flow.find_resources::<EquipmentResource>().unwrap();
    let mut resource = cell.borrow_mut().unwrap();
    let state = resource.states.get_mut(&id).unwrap();
    state.stop_requested = !enabled;
    Ok(())
}

pub fn available(f: &core::dataflow::Dataflow, r: &EquipmentResource, kind: u16) -> bool {
    r.states().iter().any(|(id, s)| {
        !s.stop_requested
            && s.elapsed == 0
            && f.get_block(*id).is_ok_and(|b| b.archetype_id == kind)
    })
}

fn equipment_status(
    flow: &core::dataflow::Dataflow,
    id: core::dataflow::BlockId,
    info: &EquipmentInfo,
    state: &EquipmentState,
) -> &'static str {
    let ticks = info.process.as_ref().map_or(0, |p| p.ticks);
    let enabled = !state.stop_requested;
    if !enabled && state.elapsed == 0 {
        "Stopped"
    } else if ticks > 0 && state.elapsed == ticks {
        "Output full"
    } else if !enabled {
        "Stopping after processing"
    } else if state.elapsed > 0 {
        "Processing"
    } else if info.process.as_ref().is_some_and(|recipe| {
        recipe.take.iter().any(|item| {
            let input = info.inventory(flow, id, INPUT).unwrap();
            flow.get_item_amount(input, item.archetype_id).unwrap() < item.amount
        })
    }) {
        "Insufficient materials"
    } else {
        "Running"
    }
}

pub fn equipment_states(f: &core::dataflow::Dataflow) -> Vec<(IVec2, u16, &'static str)> {
    let cell = f.find_resources::<EquipmentResource>().unwrap();
    let r = cell.borrow().unwrap();
    let mut ids: Vec<_> = r.states().keys().copied().collect();
    ids.sort_unstable();
    ids.into_iter()
        .map(|id| {
            let b = f.get_block(id).unwrap();
            let kind = b.archetype_id;
            (
                b.coord,
                kind,
                equipment_status(f, id, &r.definitions()[&kind], &r.states()[&id]),
            )
        })
        .collect()
}

pub fn inspect(flow: &core::dataflow::Dataflow, coord: IVec2) -> Option<Inspection> {
    let id = find_equipment(flow, coord).ok()?;
    let kind = flow.get_block(id).unwrap().archetype_id;
    let cell = flow.find_resources::<EquipmentResource>().unwrap();
    let resource = cell.borrow().unwrap();
    let state = &resource.states()[&id];
    let info = &resource.definitions()[&kind];
    let ticks = info.process.as_ref().map_or(0, |p| p.ticks);
    let enabled = !state.stop_requested;
    let status = equipment_status(flow, id, info, state);
    let mut slots = Vec::new();
    for &slot in info.inventory_roles() {
        if let Some(inventory_id) = info.inventory(flow, id, slot) {
            slots.push((slot, inventory::items(flow, inventory_id)));
        }
    }
    Some(Inspection {
        kind,
        enabled,
        status,
        elapsed: state.elapsed,
        ticks,
        slots,
    })
}

pub fn transfer(
    flow: &mut core::dataflow::Dataflow,
    coord: IVec2,
    slot: u16,
    item_id: u16,
    amount: u32,
    direction: inventory::Direction,
) -> Result<u32, inventory::TransferError> {
    let id = find_equipment(flow, coord)?;
    let bag = inventory::global(flow).ok_or("Shared inventory not found")?;
    let cell = flow.find_resources::<EquipmentResource>().unwrap();
    let deposit = matches!(direction, inventory::Direction::Deposit);
    let inventory_id = {
        let resource = cell.borrow().unwrap();
        let kind = flow.get_block(id).unwrap().archetype_id;
        let info = &resource.definitions[&kind];
        if info.role == "inlet" {
            return Err("Use the base management terminal".into());
        }
        let inventory_id = info
            .inventory(flow, id, slot)
            .ok_or("Inventory not found")?;
        if slot == PROCESSING || (deposit && slot != INPUT) {
            return Err("Cannot transfer items".into());
        }
        if deposit && !info.accepts_item(item_id) {
            return Err("Incompatible material".into());
        }
        inventory_id
    };
    inventory::transfer(flow, bag, inventory_id, item_id, amount, direction)
}
