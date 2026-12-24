use super::PlayerSystem;
use godot::prelude::{VarArray, VarDictionary, vdict};
use native_core::dataflow::{Dataflow, InventoryId, Item, Resource};

pub(super) struct CatalogEntry {
    pub id: u16,
    pub icon: String,
}

pub(super) struct InventoryResource(pub Vec<CatalogEntry>);

impl Resource for InventoryResource {}

pub fn catalog(flow: &Dataflow) -> VarDictionary {
    let mut result = VarDictionary::new();
    let cell = flow.find_resources::<InventoryResource>().unwrap();
    let catalog = cell.borrow().unwrap();
    for entry in &catalog.0 {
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
    for stack in &flow.get_item_page(id).unwrap().items {
        rows.push(
            &vdict! {"kind" => stack.archetype_id, "amount" => stack.amount},
        );
    }
    rows
}

pub fn player_items(flow: &Dataflow) -> VarArray {
    PlayerSystem::inventory(flow)
        .map(|id| items(flow, id))
        .unwrap_or_default()
}

pub fn transfer(
    flow: &mut Dataflow,
    bag: InventoryId,
    inventory_id: InventoryId,
    item_id: u16,
    amount: u32,
    deposit: bool,
) -> Result<(), &'static str> {
    let (source, destination) = if deposit { (bag, inventory_id) } else { (inventory_id, bag) };
    let amount = amount
        .min(flow.get_item_amount(source, item_id).unwrap_or(0))
        .min(flow.get_item_capacity(destination, item_id).unwrap_or(0));
    if amount == 0 {
        return Err("在庫不足または移動先が満杯です");
    }
    flow.transfer_item(
        source,
        destination,
        Item {
            archetype_id: item_id,
            amount,
        },
    )
    .map_err(|_| "移動できません")
}
