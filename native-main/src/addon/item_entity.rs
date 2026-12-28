use super::PlayerSystem;
use ahash::AHashMap;
use native_core::{Rect2, Vec2, dataflow::*};

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DropSettings {
    pub attraction_radius: f32,
    pub attraction_speed: f32,
    pub pickup_radius: f32,
}

pub(super) struct ItemEntityResource {
    settings: DropSettings,
    pub(super) archetype_id: u16,
    pub(super) drops: AHashMap<EntityId, ItemStack>,
}

impl Resource for ItemEntityResource {}

impl ItemEntityResource {
    pub(super) fn new(archetype_id: u16, settings: DropSettings) -> Self {
        Self {
            archetype_id,
            settings,
            drops: Default::default(),
        }
    }
}

pub(super) struct ItemEntityEventHandler;
impl EventHandler<EntityId> for ItemEntityEventHandler {
    fn on_remove(&self, flow: &mut Dataflow, id: EntityId) {
        flow.find_resources::<ItemEntityResource>()
            .unwrap()
            .borrow_mut()
            .unwrap()
            .drops
            .remove(&id);
    }
}

pub struct ItemEntitySystem;
impl ItemEntitySystem {
    pub(super) fn spawn(
        flow: &mut Dataflow,
        coord: Vec2,
        item: ItemStack,
    ) -> Result<EntityId, DataflowError> {
        let cell = flow.find_resources::<ItemEntityResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = flow.insert_entity(Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: flow.get_tick() as u32,
            ..Default::default()
        })?;
        resource.drops.insert(id, item);
        Ok(id)
    }

    pub fn process(flow: &mut Dataflow, delta_secs: f32) {
        let cell = flow.find_resources::<ItemEntityResource>().unwrap();
        if cell.borrow().unwrap().drops.is_empty() {
            return;
        }
        let (Some(position), Some(bag)) = (
            PlayerSystem::location(flow),
            crate::addon::inventory::global(flow),
        ) else {
            return;
        };
        let settings = cell.borrow().unwrap().settings;
        let radius = Vec2::splat(settings.attraction_radius);
        let candidates: Vec<_> = {
            let resource = cell.borrow().unwrap();
            flow.find_entity_with_hint_rect(Rect2::new(position - radius, position + radius))
                .filter(|id| resource.drops.contains_key(id))
                .copied()
                .collect()
        };
        for id in candidates {
            let Ok(entity) = flow.get_entity(id) else {
                continue;
            };
            if entity.coord.distance_squared(position) > settings.attraction_radius.powi(2) {
                continue;
            }
            let next = entity.coord.lerp(
                position,
                (delta_secs * settings.attraction_speed).clamp(0., 1.),
            );
            if next.distance_squared(position) < settings.pickup_radius.powi(2) {
                let item = cell.borrow().unwrap().drops[&id];
                let capacity = flow.get_item_capacity(bag, item.archetype_id).unwrap_or(0);
                let collected = ItemStack {
                    amount: item.amount.min(capacity),
                    ..item
                };
                if collected.amount == 0 || flow.insert_item(bag, collected).is_err() {
                    continue;
                }
                if collected.amount < item.amount {
                    cell.borrow_mut()
                        .unwrap()
                        .drops
                        .get_mut(&id)
                        .unwrap()
                        .amount -= collected.amount;
                } else if flow.remove_entity(id).is_err() {
                    flow.remove_item(bag, collected).unwrap();
                    continue;
                }
                super::inventory::collected(flow, collected);
            } else {
                let _ = flow.move_entity(id, next);
            }
        }
    }
}
pub(super) fn recover(f: &mut Dataflow, id: native_core::dataflow::EntityId) {
    let cell = f.find_resources::<ItemEntityResource>().unwrap();
    let item = cell.borrow().unwrap().drops[&id];
    let bag = crate::addon::inventory::global(f).unwrap();
    let amount = item
        .amount
        .min(f.get_item_capacity(bag, item.archetype_id).unwrap());
    if amount == 0 {
        return;
    }
    let part = ItemStack { amount, ..item };
    if f.insert_item(bag, part).is_err() {
        return;
    }
    if amount < item.amount {
        cell.borrow_mut()
            .unwrap()
            .drops
            .get_mut(&id)
            .unwrap()
            .amount -= amount;
    } else if f.remove_entity(id).is_err() {
        f.remove_item(bag, part).unwrap();
    }
}
