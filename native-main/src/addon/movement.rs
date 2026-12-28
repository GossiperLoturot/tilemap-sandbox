use super::automation::AutomationResource;
use native_core::{
    Vec2,
    dataflow::{Dataflow, Entity},
};

pub(super) fn limit_movement(flow: &Dataflow, entity: &Entity, destination: Vec2) -> Vec2 {
    let Ok(archetype) = flow.get_entity_archetype(entity.archetype_id) else {
        return destination;
    };
    let Some(body) = archetype.collision_rect else {
        return destination;
    };
    let Ok(cell) = flow.find_resources::<AutomationResource>() else {
        return destination;
    };
    let Ok(resource) = cell.borrow() else {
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
            if !resource.definitions.contains_key(&block.archetype_id) {
                continue;
            }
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
