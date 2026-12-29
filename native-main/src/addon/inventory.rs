use glam::*;
use godot::prelude::*;
use native_core as core;

use crate::addon::industry;

pub struct CatalogEntry {
    pub id: u16,
    pub icon: String,
}

pub struct InventoryResource {
    entries: Vec<CatalogEntry>,
    collected: Vec<core::dataflow::ItemStack>,
}

impl InventoryResource {
    pub fn new(entries: Vec<CatalogEntry>) -> Self {
        Self {
            entries,
            collected: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

pub fn collected(flow: &core::dataflow::Dataflow, item: core::dataflow::ItemStack) {
    let resource = flow.find_resources::<InventoryResource>().unwrap();
    resource.borrow_mut().unwrap().collected.push(item);
}

pub fn drain_events(flow: &core::dataflow::Dataflow) -> Vec<core::dataflow::ItemStack> {
    let resource = flow.find_resources::<InventoryResource>().unwrap();
    std::mem::take(&mut resource.borrow_mut().unwrap().collected)
}

impl core::dataflow::Resource for InventoryResource {}

pub fn catalog(flow: &core::dataflow::Dataflow) -> VarDictionary {
    let mut result = VarDictionary::new();
    let cell = flow.find_resources::<InventoryResource>().unwrap();
    let catalog = cell.borrow().unwrap();
    for entry in &catalog.entries {
        let item = flow.get_item_archetype(entry.id).unwrap();
        result.set(
            entry.id,
            &vdict! {
                "title" => item.display_name.as_str(),
                "image" => entry.icon.as_str(),
                "description" => item.description.as_str(),
            },
        );
    }
    result
}

pub fn items(flow: &core::dataflow::Dataflow, id: core::dataflow::InventoryId) -> VarArray {
    let mut rows = VarArray::new();
    for stack in &flow.get_inventory(id).unwrap().stacks {
        rows.push(&vdict! {"kind" => stack.archetype_id, "amount" => stack.amount});
    }
    rows
}

#[derive(Debug)]
pub enum TransferError {
    Empty,
    Full,
    Rejected(&'static str),
}

impl From<&'static str> for TransferError {
    fn from(reason: &'static str) -> Self {
        Self::Rejected(reason)
    }
}

fn transfer(
    flow: &mut core::dataflow::Dataflow,
    bag: core::dataflow::InventoryId,
    inventory_id: core::dataflow::InventoryId,
    item_id: u16,
    amount: u32,
    direction: Direction,
) -> Result<u32, TransferError> {
    let (source, destination) = if matches!(direction, Direction::Deposit) {
        (bag, inventory_id)
    } else {
        (inventory_id, bag)
    };
    let available = flow.get_item_amount(source, item_id).unwrap_or(0);
    if available == 0 {
        return Err(TransferError::Empty);
    }
    let amount = amount
        .min(available)
        .min(flow.get_item_capacity(destination, item_id).unwrap_or(0));
    if amount == 0 {
        return Err(TransferError::Full);
    }
    flow.transfer_item(
        source,
        destination,
        core::dataflow::ItemStack {
            archetype_id: item_id,
            amount,
        },
    )
    .map(|_| amount)
    .map_err(|_| TransferError::Rejected("Cannot transfer items"))
}

pub struct StartingItems(pub Vec<core::dataflow::ItemStack>);

impl core::dataflow::Resource for StartingItems {}

pub fn global(flow: &core::dataflow::Dataflow) -> Option<core::dataflow::InventoryId> {
    flow.get_global_inventory(0)
}

pub fn initialize(flow: &mut core::dataflow::Dataflow) -> Result<(), core::dataflow::DataflowError> {
    let id = flow.insert_inventories(core::dataflow::InventoryOwner::Global, &[0])?[0];
    let items = flow.find_resources::<StartingItems>()?;
    for item in std::mem::take(&mut items.borrow_mut()?.0) {
        flow.insert_item(id, item)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Direction {
    Deposit,
    Withdraw,
}

pub fn version(f: &core::dataflow::Dataflow) -> i64 {
    global(f)
        .and_then(|i| f.get_inventory(i).ok())
        .map_or(-1, |x| x.version as i64)
}

pub fn stack_limit(f: &core::dataflow::Dataflow) -> u32 {
    global(f)
        .and_then(|id| f.get_inventory(id).ok())
        .and_then(|x| f.get_inventory_archetype(x.archetype_id).ok())
        .map_or(0, |x| x.max_stack)
}

pub fn global_items(f: &core::dataflow::Dataflow) -> &[core::dataflow::ItemStack] {
    global(f)
        .and_then(|id| f.get_inventory(id).ok())
        .map_or(&[], |x| &x.stacks)
}

pub fn amount(f: &core::dataflow::Dataflow, item: u16) -> u32 {
    global(f)
        .and_then(|id| f.get_item_amount(id, item).ok())
        .unwrap_or_default()
}

pub fn transfer_equipment(
    flow: &mut core::dataflow::Dataflow,
    coord: IVec2,
    slot: u16,
    item_id: u16,
    amount: u32,
    direction: Direction,
) -> Result<u32, TransferError> {
    let id = industry::find_equipment(flow, coord)?;
    let bag = global(flow).ok_or("Shared inventory not found")?;
    let cell = flow.find_resources::<industry::AutomationResource>().unwrap();
    let deposit = matches!(direction, Direction::Deposit);
    let inventory_id = {
        let resource = cell.borrow().unwrap();
        let kind = flow.get_block(id).unwrap().archetype_id;
        let info = &resource.definitions()[&kind];
        if info.role == "inlet" {
            return Err("Use the base management terminal".into());
        }
        let inventory_id = info
            .inventory(flow, id, slot)
            .ok_or("Inventory not found")?;
        if slot == industry::PROCESSING || (deposit && slot != industry::INPUT) {
            return Err("Cannot transfer items".into());
        }
        if deposit && !info.accepts_item(item_id) {
            return Err("Incompatible material".into());
        }
        inventory_id
    };
    transfer(flow, bag, inventory_id, item_id, amount, direction)
}
