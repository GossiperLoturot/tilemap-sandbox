use glam::*;
use native_core::*;

const IDLE_VARIANT: u16 = 0;
const WALK_VARIANT: u16 = 1;

// resource

pub enum AnimalDataState {
    Init,
    WaitStart,
    Wait(f32),
    TripStart,
    Trip(Vec2),
}

pub struct AnimalData {
    pub entity_id: dataflow::EntityId,
    pub min_rest_secs: f32,
    pub max_rest_secs: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub speed: f32,
    pub state: AnimalDataState,
}

pub struct AnimalResource {
    storage: Vec<AnimalData>,
}

impl AnimalResource {
    pub fn new() -> Self {
        Self {
            storage: Default::default(),
        }
    }
}

impl dataflow::Resource for AnimalResource {}

// event handler

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WanderSettings {
    pub speed: f32,
    pub rest_seconds: [f32; 2],
    pub distance: [f32; 2],
}

pub(super) struct AnimalEventHandler(pub WanderSettings);

impl dataflow::EventHandler<dataflow::EntityId> for AnimalEventHandler {
    fn on_insert(&self, dataflow: &mut dataflow::Dataflow, id: dataflow::EntityId) {
        let resource = dataflow.find_resources::<AnimalResource>().unwrap();
        let mut resource = resource
            .borrow_mut()
            .map_err(dataflow::DataflowError::from)
            .unwrap();

        resource.storage.push(AnimalData {
            entity_id: id,
            min_rest_secs: self.0.rest_seconds[0],
            max_rest_secs: self.0.rest_seconds[1],
            min_distance: self.0.distance[0],
            max_distance: self.0.distance[1],
            speed: self.0.speed,
            state: AnimalDataState::Init,
        });
    }

    fn on_remove(&self, dataflow: &mut dataflow::Dataflow, id: dataflow::EntityId) {
        let resource = dataflow.find_resources::<AnimalResource>().unwrap();
        let mut resource = resource
            .borrow_mut()
            .map_err(dataflow::DataflowError::from)
            .unwrap();

        let index = resource
            .storage
            .iter()
            .position(|data| data.entity_id == id)
            .unwrap();
        resource.storage.swap_remove(index);
    }
}

// system

pub struct AnimalSystem;

impl AnimalSystem {
    pub fn process(
        dataflow: &mut dataflow::Dataflow,
        delta_secs: f32,
    ) -> Result<(), dataflow::DataflowError> {
        let resource = dataflow.find_resources::<AnimalResource>()?;
        let mut resource = resource
            .borrow_mut()
            .map_err(dataflow::DataflowError::from)?;

        let rng = &mut rand::rng();
        for data in resource.storage.iter_mut() {
            let entity = dataflow.get_entity(data.entity_id).unwrap().clone();

            match data.state {
                AnimalDataState::Init => {
                    data.state = AnimalDataState::WaitStart;
                }
                AnimalDataState::WaitStart => {
                    dataflow
                        .modify_entity_variant(data.entity_id, IDLE_VARIANT)
                        .unwrap();
                    dataflow
                        .modify_entity_tick(data.entity_id, dataflow.get_tick() as u32)
                        .unwrap();
                    let wait_secs =
                        rand::RngExt::random_range(rng, data.min_rest_secs..data.max_rest_secs);
                    data.state = AnimalDataState::Wait(wait_secs);
                }
                AnimalDataState::Wait(wait_secs) => {
                    if wait_secs <= 0.0 {
                        data.state = AnimalDataState::TripStart;
                    } else {
                        let new_wait_secs = wait_secs - delta_secs;
                        data.state = AnimalDataState::Wait(new_wait_secs);
                    }
                }
                AnimalDataState::TripStart => {
                    dataflow
                        .modify_entity_variant(data.entity_id, WALK_VARIANT)
                        .unwrap();
                    dataflow
                        .modify_entity_tick(data.entity_id, dataflow.get_tick() as u32)
                        .unwrap();
                    let angle = rand::RngExt::random_range(rng, 0.0..std::f32::consts::PI * 2.0);
                    let distance =
                        rand::RngExt::random_range(rng, data.min_distance..data.max_distance);
                    let destination = entity.coord + Vec2::from_angle(angle) * distance;
                    data.state = AnimalDataState::Trip(destination);
                }
                AnimalDataState::Trip(destination) => {
                    if entity.coord != destination {
                        let difference = destination - entity.coord;
                        let distance = difference.length();
                        let direction = difference / distance;
                        let velocity = distance.min(data.speed * delta_secs);
                        let step_target = entity.coord + direction * velocity;
                        let new_coord =
                            super::movement::limit_movement(dataflow, &entity, step_target);
                        dataflow.move_entity(data.entity_id, new_coord).unwrap();
                        if new_coord != step_target {
                            data.state = AnimalDataState::WaitStart;
                        }
                    } else {
                        data.state = AnimalDataState::WaitStart;
                    }
                }
            }
        }

        Ok(())
    }
}
