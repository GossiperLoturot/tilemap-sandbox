use native_core as core;

pub struct ItemInfo {
    pub id: u16,
    pub title: String,
    pub image: String,
    pub description: String,
}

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

    #[cfg(test)]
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

pub fn catalog(flow: &core::dataflow::Dataflow) -> Vec<ItemInfo> {
    let cell = flow.find_resources::<InventoryResource>().unwrap();
    let catalog = cell.borrow().unwrap();
    catalog
        .entries
        .iter()
        .map(|entry| {
            let item = flow.get_item_archetype(entry.id).unwrap();
            ItemInfo {
                id: entry.id,
                title: item.display_name.clone(),
                image: entry.icon.clone(),
                description: item.description.clone(),
            }
        })
        .collect()
}

pub fn items(
    flow: &core::dataflow::Dataflow,
    id: core::dataflow::InventoryId,
) -> Vec<core::dataflow::ItemStack> {
    flow.get_inventory(id).unwrap().stacks.clone()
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

pub fn initialize(
    flow: &mut core::dataflow::Dataflow,
) -> Result<(), core::dataflow::DataflowError> {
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

pub fn amount(f: &core::dataflow::Dataflow, item: u16) -> u32 {
    global(f)
        .and_then(|id| f.get_item_amount(id, item).ok())
        .unwrap_or_default()
}

pub struct CargoHandler(pub u16);
impl core::dataflow::EventHandler<u64> for CargoHandler {
    fn on_insert(&self, f: &mut core::dataflow::Dataflow, id: u64) {
        f.insert_inventories(core::dataflow::InventoryOwner::Entity(id), &[self.0])
            .expect("registered vehicle cargo");
    }
    fn on_remove(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::EntityId) {
        super::interaction::remove_entity(flow, id);
    }
}
pub fn destroy(f: &mut core::dataflow::Dataflow, id: u64) -> bool {
    let mut drops = Vec::new();
    if let Some(inv) = f.get_entity_inventory(id, 0) {
        let items = f.get_inventory(inv).unwrap().stacks.clone();
        let pos = f.get_entity(id).unwrap().coord;
        for item in items {
            match super::item_entity::ItemEntitySystem::spawn(f, pos, item) {
                Ok(drop) => drops.push(drop),
                Err(_) => {
                    for drop in drops {
                        let _ = f.remove_entity(drop);
                    }
                    return false;
                }
            }
        }
    }
    if f.remove_entity(id).is_ok() {
        return true;
    }
    for drop in drops {
        let _ = f.remove_entity(drop);
    }
    false
}
