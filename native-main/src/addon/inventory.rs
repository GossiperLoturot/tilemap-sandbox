use super::PlayerSystem;
use godot::prelude::{VarArray, VarDictionary, vdict};
use native_core::{
    ContextBuilder, ItemInfo,
    dataflow::{Dataflow, InventoryId, Item, Resource},
};

// Registry key, title, icon and description share the same registration order.
pub(super) const ITEMS: [(&str, &str, &str, &str); 6] = [
    ("demo:ore", "鉄鉱石", "mixpebbles", "炉で精錬できる鉱石"),
    (
        "demo:ingot",
        "鉄インゴット",
        "package",
        "鉄鉱石を精錬した素材",
    ),
    ("item_grass", "草", "mixgrass", "草地から採集"),
    (
        "item_fallenleaves",
        "落ち葉",
        "fallenleaves",
        "落ち葉から採集",
    ),
    ("item_mixpebbles", "小石", "mixpebbles", "小石から採集"),
    ("item_wood", "木材", "wood", "オークの木から採集"),
];

struct InventoryResource {
    ids: [u16; ITEMS.len()],
}
impl Resource for InventoryResource {}

pub fn register(builder: &mut ContextBuilder) {
    for (name, title, _, description) in ITEMS {
        builder.add_item(name.into(), move |_| ItemInfo {
            display_name: title.into(),
            description: description.into(),
        });
    }
    builder.add_resource(|reg| InventoryResource {
        ids: ITEMS.map(|(key, ..)| reg.get(key)),
    });
}

pub fn catalog(f: &Dataflow) -> VarDictionary {
    let mut result = VarDictionary::new();
    let ids = f
        .find_resources::<InventoryResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .ids;
    for (id, (_, title, icon, description)) in ids.into_iter().zip(ITEMS) {
        let path = format!("res://images/{}.webp", icon);
        result.set(
            id,
            &vdict! {"title"=>title,"image"=>path.as_str(),"description"=>description},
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
