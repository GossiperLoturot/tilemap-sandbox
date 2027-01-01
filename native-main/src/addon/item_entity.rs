use glam::*;
use native_core as core;

use crate::addon::{inventory, player};

#[derive(Clone, Copy, serde::Deserialize)]
pub struct DropSettings {
    pub attraction_radius: f32,
    pub attraction_speed: f32,
    pub pickup_radius: f32,
}

pub struct ItemEntityResource {
    settings: DropSettings,
    archetype_id: u16,
    drops: ahash::AHashMap<core::dataflow::EntityId, core::dataflow::ItemStack>,
}

impl core::dataflow::Resource for ItemEntityResource {}

impl ItemEntityResource {
    pub fn new(archetype_id: u16, settings: DropSettings) -> Self {
        Self {
            archetype_id,
            settings,
            drops: Default::default(),
        }
    }

    pub fn archetype_id(&self) -> u16 {
        self.archetype_id
    }

    pub fn get(&self, id: core::dataflow::EntityId) -> Option<core::dataflow::ItemStack> {
        self.drops.get(&id).copied()
    }

    #[cfg(test)]
    pub fn contains(&self, id: core::dataflow::EntityId) -> bool {
        self.drops.contains_key(&id)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.drops.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.drops.is_empty()
    }

    #[cfg(test)]
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (core::dataflow::EntityId, core::dataflow::ItemStack)> + '_ {
        self.drops.iter().map(|(&id, &stack)| (id, stack))
    }
}

pub struct ItemEntityEventHandler;

impl core::dataflow::EventHandler<core::dataflow::EntityId> for ItemEntityEventHandler {
    fn on_remove(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::EntityId) {
        super::movement::remove(flow, id);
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
    pub fn spawn(
        flow: &mut core::dataflow::Dataflow,
        coord: Vec2,
        item: core::dataflow::ItemStack,
    ) -> Result<core::dataflow::EntityId, core::dataflow::DataflowError> {
        let cell = flow.find_resources::<ItemEntityResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = flow.insert_entity(core::dataflow::Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: flow.get_tick() as u32,
            ..Default::default()
        })?;
        resource.drops.insert(id, item);
        Ok(id)
    }

    pub fn process(flow: &mut core::dataflow::Dataflow, delta_secs: f32) {
        let cell = flow.find_resources::<ItemEntityResource>().unwrap();
        if cell.borrow().unwrap().drops.is_empty() {
            return;
        }
        let (Some(position), Some(bag)) = (
            player::PlayerSystem::location(flow),
            inventory::global(flow),
        ) else {
            return;
        };
        let settings = cell.borrow().unwrap().settings;
        let radius = Vec2::splat(settings.attraction_radius);
        let candidates: Vec<_> = {
            let resource = cell.borrow().unwrap();
            flow.find_entity_with_hint_rect(core::Rect2::new(position - radius, position + radius))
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
                let collected = core::dataflow::ItemStack {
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
                inventory::collected(flow, collected);
            } else {
                let _ = super::movement::move_entity(flow, id, next);
            }
        }
    }
}

pub fn recover(f: &mut core::dataflow::Dataflow, id: core::dataflow::EntityId) {
    let cell = f.find_resources::<ItemEntityResource>().unwrap();
    let item = cell.borrow().unwrap().drops[&id];
    let bag = inventory::global(f).unwrap();
    let amount = item
        .amount
        .min(f.get_item_capacity(bag, item.archetype_id).unwrap());
    if amount == 0 {
        return;
    }
    let part = core::dataflow::ItemStack { amount, ..item };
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
