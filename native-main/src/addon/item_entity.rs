use super::PlayerSystem;
use ahash::AHashMap;
use godot::prelude::load;
use native_core::{self as core, Rect2, Vec2, dataflow::*};

pub(super) struct ItemEntityResource {
    archetype_id: u16,
    pub(super) drops: AHashMap<EntityId, Item>,
}

impl Resource for ItemEntityResource {}

impl ItemEntityResource {
    pub(super) fn new(archetype_id: u16) -> Self {
        Self {
            archetype_id,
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
    pub fn register(b: &mut core::ContextBuilder) {
        const KEY: &str = "entity_package";
        b.add_entity(KEY.into(), |_| core::EntityInfo {
            display_name: KEY.into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/package.webp")],
                step_tick: 4,
                is_loop: false,
            }],
            rendering_rect: Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
            y_sorting: true,
            event_handler: core::EventHandler::new(ItemEntityEventHandler),
            ..Default::default()
        });
        b.add_resource(|reg| ItemEntityResource::new(reg.get(KEY)));
    }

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
        let radius = Vec2::splat(2.0);
        let candidates: Vec<_> = {
            let r = cell.borrow().unwrap();
            f.find_entity_with_hint_rect(Rect2::new(pos - radius, pos + radius))
                .filter(|id| r.drops.contains_key(id))
                .copied()
                .collect()
        };
        for id in candidates {
            let Ok(e) = f.get_entity(id) else { continue };
            if e.coord.distance_squared(pos) > 4.0 {
                continue;
            }
            let next = e.coord.lerp(pos, (dt * 10.).clamp(0., 1.));
            if next.distance_squared(pos) < 0.25 {
                let item = cell.borrow().unwrap().drops[&id].clone();
                if f.insert_item(bag, item.clone()).is_ok() && f.remove_entity(id).is_err() {
                    f.remove_item(bag, item).unwrap();
                }
            } else {
                let _ = f.move_entity(id, next);
            }
        }
    }
}
