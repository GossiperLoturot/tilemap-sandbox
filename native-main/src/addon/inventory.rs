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

pub fn transfer(
    flow: &mut Dataflow,
    bag: InventoryId,
    inventory_id: InventoryId,
    item_id: u16,
    amount: u32,
    deposit: bool,
) -> Result<u32, TransferError> {
    let (source, destination) = if deposit {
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
    .map_err(|_| TransferError::Rejected("移動できません"))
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
