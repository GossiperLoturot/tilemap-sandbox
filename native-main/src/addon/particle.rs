use glam::*;
use native_core as core;
use rand::RngExt;

#[derive(Clone, Copy, serde::Deserialize)]
pub struct ParticleSettings {
    pub lifetime_seconds: f32,
    pub scatter_density: f32,
}

pub struct ParticleResource {
    settings: ParticleSettings,
    archetype_id: u16,
    particles: ahash::AHashMap<core::dataflow::EntityId, f32>,
}

impl core::dataflow::Resource for ParticleResource {}

impl ParticleResource {
    pub fn new(archetype_id: u16, settings: ParticleSettings) -> Self {
        Self {
            archetype_id,
            settings,
            particles: Default::default(),
        }
    }

    pub fn archetype_id(&self) -> u16 {
        self.archetype_id
    }

    #[cfg(test)]
    pub fn ids(&self) -> impl Iterator<Item = core::dataflow::EntityId> + '_ {
        self.particles.keys().copied()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    #[cfg(test)]
    pub fn contains(&self, id: core::dataflow::EntityId) -> bool {
        self.particles.contains_key(&id)
    }
}

pub struct ParticleEventHandler;

impl core::dataflow::EventHandler<core::dataflow::EntityId> for ParticleEventHandler {
    fn on_remove(&self, flow: &mut core::dataflow::Dataflow, id: core::dataflow::EntityId) {
        super::movement::remove(flow, id);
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
    pub fn spawn(
        flow: &mut core::dataflow::Dataflow,
        coord: Vec2,
    ) -> Result<core::dataflow::EntityId, core::dataflow::DataflowError> {
        let cell = flow.find_resources::<ParticleResource>()?;
        let mut resource = cell.borrow_mut()?;
        let id = flow.insert_entity(core::dataflow::Entity {
            coord,
            archetype_id: resource.archetype_id,
            tick: flow.get_tick() as u32,
            ..Default::default()
        })?;
        let lifetime = resource.settings.lifetime_seconds;
        resource.particles.insert(id, lifetime);
        Ok(id)
    }

    pub fn scatter(flow: &mut core::dataflow::Dataflow, rect: core::Rect2) {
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

    pub fn process(flow: &mut core::dataflow::Dataflow, delta_secs: f32) {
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
