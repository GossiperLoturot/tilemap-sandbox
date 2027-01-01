use glam::*;
use native_core as core;

pub fn limit_movement(
    flow: &core::dataflow::Dataflow,
    entity: &core::dataflow::Entity,
    destination: Vec2,
) -> Vec2 {
    let Ok(archetype) = flow.get_entity_archetype(entity.archetype_id) else {
        return destination;
    };

    let Some(body) = archetype.collision_rect else {
        return destination;
    };

    let mut position = entity.coord;
    for axis in 0..2 {
        let desired = destination[axis];
        if desired == position[axis] {
            continue;
        }
        let other_axis = 1 - axis;
        let mut end = position;
        end[axis] = desired;
        let swept = (body + position).maximum(body + end);
        let mut allowed = desired;
        for block in flow
            .find_block_with_collision_rect(swept)
            .filter_map(|id| flow.get_block(*id).ok())
        {
            let Some(obstacle) = flow
                .get_block_archetype(block.archetype_id)
                .ok()
                .and_then(|info| info.collision_rect(block.coord))
            else {
                continue;
            };
            let near_side = obstacle.min - body.max;
            let far_side = obstacle.max - body.min;
            if position[other_axis] <= near_side[other_axis]
                || position[other_axis] >= far_side[other_axis]
            {
                continue;
            }
            if desired > position[axis] && position[axis] <= near_side[axis] {
                allowed = allowed.min(near_side[axis]);
            } else if desired < position[axis] && position[axis] >= far_side[axis] {
                allowed = allowed.max(far_side[axis]);
            }
        }
        // The second axis starts at the clamped position so movement can slide along a wall.
        position[axis] = allowed;
    }
    position
}

// resource

#[derive(Default)]
pub struct MovementResource {
    frame: u64,
    seconds: f32,
    states: ahash::AHashMap<core::dataflow::EntityId, Motion>,
}

#[derive(Default)]
struct Motion {
    frame: u64,
    delta: Vec2,
    direction: Vec2,
}

impl core::dataflow::Resource for MovementResource {}

impl MovementResource {
    pub fn begin_frame(&mut self, seconds: f32) {
        self.frame = self.frame.wrapping_add(1);
        self.seconds = seconds;
    }
    pub fn motion(&self, id: core::dataflow::EntityId) -> (Vec2, Vec2) {
        let Some(m) = self.states.get(&id) else {
            return Default::default();
        };
        let velocity = if m.frame == self.frame && self.seconds > 0. {
            m.delta / self.seconds
        } else {
            Vec2::ZERO
        };
        (velocity, m.direction)
    }
}

pub fn remove(flow: &core::dataflow::Dataflow, id: core::dataflow::EntityId) {
    if let Ok(cell) = flow.find_resources::<MovementResource>() {
        cell.borrow_mut().unwrap().states.remove(&id);
    }
}

// Accumulate actual displacement, including collision limits and knockback.
pub fn move_entity(
    flow: &mut core::dataflow::Dataflow,
    id: core::dataflow::EntityId,
    destination: Vec2,
) -> Result<(), core::dataflow::DataflowError> {
    let step = destination - flow.get_entity(id)?.coord;
    flow.move_entity(id, destination)?;
    if let Some(direction) = step.try_normalize()
        && let Ok(cell) = flow.find_resources::<MovementResource>()
    {
        let mut resource = cell.borrow_mut().unwrap();
        let frame = resource.frame;
        let state = resource.states.entry(id).or_default();
        if state.frame != frame {
            state.frame = frame;
            state.delta = Vec2::ZERO;
        }
        state.delta += step;
        state.direction = direction;
    }
    Ok(())
}
