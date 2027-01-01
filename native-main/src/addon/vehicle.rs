use super::{CommandError as Error, interaction::InteractionTarget, movement};
use glam::*;
use native_core::dataflow::Dataflow;
use std::collections::{HashMap, HashSet};

// resource
#[derive(Default)]
pub struct VehicleResource {
    pub light: HashSet<InteractionTarget>,
    pub aim: HashMap<InteractionTarget, Vec2>,
    pub(super) state: Option<(InteractionTarget, InteractionTarget)>,
}
impl VehicleResource {
    pub fn vehicle(&self) -> Option<InteractionTarget> {
        self.state.map(|s| s.1)
    }
    pub fn rider(&self) -> Option<InteractionTarget> {
        self.state.map(|s| s.0)
    }

    pub fn exit(
        dataflow: &Dataflow,
        actor: InteractionTarget,
        vehicle: InteractionTarget,
    ) -> Result<Vec2, Error> {
        let entity = dataflow.get_entity(actor.id()).unwrap();
        let origin = dataflow.get_entity(vehicle.id()).unwrap().coord;
        let body = dataflow
            .get_entity_archetype(entity.archetype_id)
            .unwrap()
            .collision_rect
            .ok_or(Error::Rejected("Missing body"))?;
        let dest = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
            .into_iter()
            .map(|dir| origin + dir * 2.)
            .find(|&q| {
                dataflow
                    .find_block_with_collision_rect(body + q)
                    .next()
                    .is_none()
                    && dataflow
                        .find_entity_with_collision_rect(body + q)
                        .all(|&x| x == actor.id())
            })
            .ok_or(Error::Rejected("No safe exit"))?;
        Ok(dest)
    }
    pub fn drive(&self, dataflow: &mut Dataflow, dir: Vec2, brake: f32, delta_secs: f32) {
        if let Some(vehicle) = self.vehicle() {
            let entity = dataflow.get_entity(vehicle.id()).unwrap();
            let dest = movement::limit_movement(
                dataflow,
                entity,
                entity.coord + dir * delta_secs * 8. * (1. - brake),
            );
            let _ = movement::move_entity(dataflow, vehicle.id(), dest);
        }
    }
}
