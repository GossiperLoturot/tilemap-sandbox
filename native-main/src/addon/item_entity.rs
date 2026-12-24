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
    pub(super) drops: AHashMap<EntityId, Item>,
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
    fn on_remove(&self, f: &mut Dataflow, id: EntityId) {
        f.find_resources::<ItemEntityResource>()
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
        f: &mut Dataflow,
        coord: Vec2,
        item: Item,
    ) -> Result<EntityId, DataflowError> {
        let cell = f.find_resources::<ItemEntityResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = f.insert_entity(Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: f.get_tick() as u32,
            ..Default::default()
        })?;
        resource.drops.insert(id, item);
        Ok(id)
    }

    pub fn process(f: &mut Dataflow, dt: f32) {
        let cell = f.find_resources::<ItemEntityResource>().unwrap();
        if cell.borrow().unwrap().drops.is_empty() {
            return;
        }
        let (Some(pos), Some(bag)) = (PlayerSystem::location(f), PlayerSystem::inventory(f)) else {
            return;
        };
        let settings = cell.borrow().unwrap().settings;
        let radius = Vec2::splat(settings.attraction_radius);
        let candidates: Vec<_> = {
            let r = cell.borrow().unwrap();
            f.find_entity_with_hint_rect(Rect2::new(pos - radius, pos + radius))
                .filter(|id| r.drops.contains_key(id))
                .copied()
                .collect()
        };
        for id in candidates {
            let Ok(e) = f.get_entity(id) else { continue };
            if e.coord.distance_squared(pos) > settings.attraction_radius.powi(2) {
                continue;
            }
            let next = e.coord.lerp(pos, (dt * settings.attraction_speed).clamp(0., 1.));
            if next.distance_squared(pos) < settings.pickup_radius.powi(2) {
                let item = cell.borrow().unwrap().drops[&id].clone();
                let capacity = f.get_item_capacity(bag, item.archetype_id).unwrap_or(0);
                let collected = Item { amount: item.amount.min(capacity), ..item };
                if collected.amount == 0 || f.insert_item(bag, collected.clone()).is_err() {
                    continue;
                }
                if collected.amount < item.amount {
                    cell.borrow_mut().unwrap().drops.get_mut(&id).unwrap().amount -= collected.amount;
                } else if f.remove_entity(id).is_err() {
                    f.remove_item(bag, collected).unwrap();
                }
            } else {
                let _ = f.move_entity(id, next);
            }
        }
    }
}
