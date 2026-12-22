use ahash::AHashMap;
use godot::prelude::load;
use native_core::{self as core, Rect2, Vec2, dataflow::*};
use rand::RngExt;

pub(super) struct ParticleResource {
    archetype_id: u16,
    pub(super) particles: AHashMap<EntityId, f32>,
}

impl Resource for ParticleResource {}

impl ParticleResource {
    pub(super) fn new(archetype_id: u16) -> Self {
        Self {
            archetype_id,
            particles: Default::default(),
        }
    }
}

pub(super) struct ParticleEventHandler;
impl EventHandler<EntityId> for ParticleEventHandler {
    fn on_remove(&self, f: &mut Dataflow, id: EntityId) {
        f.find_resources::<ParticleResource>()
            .unwrap()
            .borrow_mut()
            .unwrap()
            .particles
            .remove(&id);
    }
}

pub struct ParticleSystem;
impl ParticleSystem {
    pub fn register(b: &mut core::ContextBuilder) {
        const KEY: &str = "entity_particle";
        b.add_entity(KEY.into(), |_| core::EntityInfo {
            display_name: KEY.into(),
            sprites: vec![core::SpriteInfo {
                images: vec![
                    load("res://images/break_0.webp"),
                    load("res://images/break_1.webp"),
                ],
                step_tick: 4,
                is_loop: false,
            }],
            rendering_rect: Rect2::new(Vec2::splat(-1.0), Vec2::splat(1.0)),
            y_sorting: true,
            event_handler: core::EventHandler::new(ParticleEventHandler),
            ..Default::default()
        });
        b.add_resource(|reg| ParticleResource::new(reg.get(KEY)));
    }

    pub(super) fn spawn(f: &mut Dataflow, coord: Vec2) -> Result<EntityId, DataflowError> {
        let cell = f.find_resources::<ParticleResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = f.insert_entity(Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: f.get_tick() as u32,
            ..Default::default()
        })?;
        resource.particles.insert(id, 0.333);
        Ok(id)
    }

    pub(super) fn scatter(f: &mut Dataflow, rect: Rect2) {
        // Cover the full sprite, including the canopy beyond a tree's footprint.
        let count = (rect.size().element_product() / 4.0).ceil() as usize;
        let mut rng = rand::rng();
        for _ in 0..count {
            let position = Vec2::new(
                rng.random_range(rect.min.x..rect.max.x),
                rng.random_range(rect.min.y..rect.max.y),
            );
            let _ = Self::spawn(f, position);
        }
    }

    pub fn process(f: &mut Dataflow, dt: f32) {
        let cell = f.find_resources::<ParticleResource>().unwrap();
        let expired: Vec<_> = cell
            .borrow_mut()
            .unwrap()
            .particles
            .iter_mut()
            .filter_map(|(&id, time)| {
                *time -= dt;
                (*time <= 0.).then_some(id)
            })
            .collect();
        for id in expired {
            let _ = f.remove_entity(id);
        }
    }
}
