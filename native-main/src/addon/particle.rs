use ahash::AHashMap;
use native_core::{Rect2, Vec2, dataflow::*};
use rand::RngExt;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParticleSettings {
    pub lifetime_seconds: f32,
    pub scatter_density: f32,
}

pub(super) struct ParticleResource {
    settings: ParticleSettings,
    pub(super) archetype_id: u16,
    pub(super) particles: AHashMap<EntityId, f32>,
}

impl Resource for ParticleResource {}

impl ParticleResource {
    pub(super) fn new(archetype_id: u16, settings: ParticleSettings) -> Self {
        Self {
            archetype_id,
            settings,
            particles: Default::default(),
        }
    }
}

pub(super) struct ParticleEventHandler;
impl EventHandler<EntityId> for ParticleEventHandler {
    fn on_remove(&self, flow: &mut Dataflow, id: EntityId) {
        flow.find_resources::<ParticleResource>()
            .unwrap()
            .borrow_mut()
            .unwrap()
            .particles
            .remove(&id);
    }
}

pub struct ParticleSystem;
impl ParticleSystem {
    pub(super) fn spawn(flow: &mut Dataflow, coord: Vec2) -> Result<EntityId, DataflowError> {
        let cell = flow.find_resources::<ParticleResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = flow.insert_entity(Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: flow.get_tick() as u32,
            ..Default::default()
        })?;
        let lifetime = resource.settings.lifetime_seconds;
        resource.particles.insert(id, lifetime);
        Ok(id)
    }

    pub(super) fn scatter(flow: &mut Dataflow, rect: Rect2) {
        // Cover the full sprite, including the canopy beyond a tree's footprint.
        let cell = flow.find_resources::<ParticleResource>().unwrap();
        let density = cell.borrow().unwrap().settings.scatter_density;
        let count = (rect.size().element_product() * density).ceil() as usize;
        let mut rng = rand::rng();
        for _ in 0..count {
            let position = Vec2::new(
                rng.random_range(rect.min.x..rect.max.x),
                rng.random_range(rect.min.y..rect.max.y),
            );
            let _ = Self::spawn(flow, position);
        }
    }

    pub fn process(flow: &mut Dataflow, delta_secs: f32) {
        let cell = flow.find_resources::<ParticleResource>().unwrap();
        let expired: Vec<_> = cell
            .borrow_mut()
            .unwrap()
            .particles
            .iter_mut()
            .filter_map(|(&id, time)| {
                *time -= delta_secs;
                (*time <= 0.).then_some(id)
            })
            .collect();
        for id in expired {
            let _ = flow.remove_entity(id);
        }
    }
}
