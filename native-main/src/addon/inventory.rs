use godot::prelude::{VarArray, VarDictionary, vdict};
use native_core::dataflow::{Dataflow, InventoryId, ItemStack, Resource};

pub(super) struct CatalogEntry {
    pub id: u16,
    pub icon: String,
}

pub(super) struct InventoryResource {
    pub entries: Vec<CatalogEntry>,
    collected: Vec<ItemStack>,
}

impl InventoryResource {
    pub(super) fn new(entries: Vec<CatalogEntry>) -> Self {
        Self {
            entries,
            collected: Vec::new(),
        }
    }
}

pub(super) fn collected(flow: &Dataflow, item: ItemStack) {
    let resource = flow.find_resources::<InventoryResource>().unwrap();
    resource.borrow_mut().unwrap().collected.push(item);
}

pub(crate) fn drain_events(flow: &Dataflow) -> Vec<ItemStack> {
    let resource = flow.find_resources::<InventoryResource>().unwrap();
    std::mem::take(&mut resource.borrow_mut().unwrap().collected)
}

impl Resource for InventoryResource {}

pub fn catalog(flow: &Dataflow) -> VarDictionary {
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

pub(crate) fn items(flow: &Dataflow, id: InventoryId) -> VarArray {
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
    flow: &mut Dataflow,
    bag: InventoryId,
    inventory_id: InventoryId,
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
        ItemStack {
            archetype_id: item_id,
            amount,
        },
    )
    .map(|_| amount)
    .map_err(|_| TransferError::Rejected("Cannot transfer items"))
}
pub(crate) struct StartingItems(pub Vec<native_core::dataflow::ItemStack>);
impl Resource for StartingItems {}
pub(crate) fn global(flow: &Dataflow) -> Option<InventoryId> {
    flow.get_global_inventory(0)
}
pub(crate) fn initialize(flow: &mut Dataflow) -> Result<(), native_core::dataflow::DataflowError> {
    use native_core::dataflow::InventoryOwner;
    let id = flow.insert_inventories(InventoryOwner::Global, &[0])?[0];
    let items = flow.find_resources::<StartingItems>()?;
    for item in std::mem::take(&mut items.borrow_mut()?.0) {
        flow.insert_item(id, item)?;
    }
    Ok(())
}

use super::industry::{AutomationResource, INPUT, PROCESSING, find_equipment};
use native_core::IVec2;
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Deposit,
    Withdraw,
}

pub(crate) fn version(f: &Dataflow) -> i64 {
    global(f)
        .and_then(|i| f.get_inventory(i).ok())
        .map_or(-1, |x| x.version as i64)
}
pub(crate) fn stack_limit(f: &Dataflow) -> u32 {
    global(f)
        .and_then(|id| f.get_inventory(id).ok())
        .and_then(|x| f.get_inventory_archetype(x.archetype_id).ok())
        .map_or(0, |x| x.max_stack)
}
pub(crate) fn global_items(f: &Dataflow) -> &[ItemStack] {
    global(f)
        .and_then(|id| f.get_inventory(id).ok())
        .map_or(&[], |x| &x.stacks)
}
pub(crate) fn amount(f: &Dataflow, item: u16) -> u32 {
    global(f)
        .and_then(|id| f.get_item_amount(id, item).ok())
        .unwrap_or_default()
}
pub(crate) fn transfer_equipment(
    flow: &mut Dataflow,
    coord: IVec2,
    slot: u16,
    item_id: u16,
    amount: u32,
    direction: Direction,
) -> Result<u32, TransferError> {
    let id = find_equipment(flow, coord)?;
    let bag = global(flow).ok_or("Shared inventory not found")?;
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    let deposit = matches!(direction, Direction::Deposit);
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
    transfer(flow, bag, inventory_id, item_id, amount, direction)
}
