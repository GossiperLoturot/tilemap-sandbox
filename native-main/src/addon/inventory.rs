use super::PlayerSystem;
use godot::prelude::{VarArray, VarDictionary, vdict};
use native_core::dataflow::{Dataflow, InventoryId, Item, Resource};

pub(super) struct CatalogEntry {
    pub id: u16,
    pub icon: String,
}

pub(super) struct InventoryResource(pub Vec<CatalogEntry>);

impl Resource for InventoryResource {}

pub fn catalog(f: &Dataflow) -> VarDictionary {
    let mut result = VarDictionary::new();
    let cell = f.find_resources::<InventoryResource>().unwrap();
    let catalog = cell.borrow().unwrap();
    for entry in &catalog.0 {
        let item = f.get_item_archetype(entry.id).unwrap();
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

pub(crate) fn items(f: &Dataflow, id: InventoryId) -> VarArray {
    let mut rows = VarArray::new();
    for stack in &f.get_item_page(id).unwrap().items {
        let title = &f
            .get_item_archetype(stack.archetype_id)
            .unwrap()
            .display_name;
        rows.push(
            &vdict! {"title"=>title.as_str(),"kind"=>stack.archetype_id,"amount"=>stack.amount},
        );
    }
    rows
}

pub fn player_items(f: &Dataflow) -> VarArray {
    PlayerSystem::inventory(f)
        .map(|id| items(f, id))
        .unwrap_or_default()
}

pub fn transfer(
    f: &mut Dataflow,
    bag: InventoryId,
    inv: InventoryId,
    key: u16,
    amount: u32,
    deposit: bool,
) -> Result<(), &'static str> {
    let (src, dst) = if deposit { (bag, inv) } else { (inv, bag) };
    let amount = amount
        .min(f.get_item_amount(src, key).unwrap_or(0))
        .min(f.get_item_capacity(dst, key).unwrap_or(0));
    if amount == 0 {
        return Err("在庫不足または移動先が満杯です");
    }
    f.transfer_item(
        src,
        dst,
        Item {
            archetype_id: key,
            amount,
        },
    )
    .map_err(|_| "移動できません")
}
