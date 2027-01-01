use super::{
    CommandError,
    combat::trace,
    interaction::{InteractionDefinitions, InteractionTarget},
};
use glam::*;
use native_core::dataflow::*;

// resource
struct ProjectileData {
    owner: Option<InteractionTarget>,
    body: InteractionTarget,
    velocity: Vec2,
    life: f32,
}
#[derive(Default)]
pub struct ProjectileResource {
    shots: Vec<ProjectileData>,
}
impl ProjectileResource {
    pub fn remove(&mut self, target: InteractionTarget) {
        self.shots.retain_mut(|shot| {
            shot.owner = shot.owner.filter(|owner| *owner != target);
            target != shot.body
        });
    }
    pub fn shoot(
        &mut self,
        dataflow: &mut Dataflow,
        owner: InteractionTarget,
        coord: Vec2,
        dir: Vec2,
        charge: f32,
    ) -> Result<(), CommandError> {
        let archetype_id = dataflow
            .find_resources::<InteractionDefinitions>()
            .ok()
            .and_then(|r| r.borrow().ok()?.projectile)
            .ok_or(CommandError::NotFound("Missing projectile"))?;
        let id = dataflow
            .insert_entity(Entity {
                archetype_id,
                coord,
                ..Default::default()
            })
            .map_err(|_| CommandError::Rejected("Cannot fire"))?;
        self.shots.push(ProjectileData {
            owner: Some(owner),
            body: InteractionTarget::new(dataflow, 3, id).unwrap(),
            velocity: dir * (10. + charge * 18.),
            life: 2.,
        });
        Ok(())
    }
    pub fn process(
        &mut self,
        dataflow: &mut Dataflow,
        delta_secs: f32,
        rider: Option<InteractionTarget>,
        damage: &mut Vec<(InteractionTarget, Vec2)>,
        expired: &mut Vec<EntityId>,
    ) {
        self.shots.retain_mut(|shot| {
            if !shot.body.valid(dataflow) {
                return false;
            }
            let p = dataflow.get_entity(shot.body.id()).unwrap().coord;
            let v = shot.velocity * delta_secs.min(shot.life);
            let (stop, hits) = trace(dataflow, p, v, shot.owner, rider, false);
            for target in hits {
                damage.push((target, shot.velocity.normalize()))
            }
            shot.life -= delta_secs;
            if stop || shot.life <= 0. {
                expired.push(shot.body.id());
                false
            } else {
                let _ = super::movement::move_entity(dataflow, shot.body.id(), p + v);
                true
            }
        });
    }
}
