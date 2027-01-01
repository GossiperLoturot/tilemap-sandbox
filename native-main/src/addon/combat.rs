use super::{interaction::InteractionTarget, movement};
use glam::*;
use native_core::{Rect2, dataflow::*};
use std::collections::{HashMap, HashSet};
struct MeleeData {
    owner: InteractionTarget,
    dir: Vec2,
    elapsed: f32,
    hit: HashSet<InteractionTarget>,
}

#[derive(Default)]
pub struct CombatResource {
    swings: Vec<MeleeData>,
    pub projectiles: super::projectile::ProjectileResource,
    hp: HashMap<InteractionTarget, i32>,
    impulse: HashMap<InteractionTarget, Vec2>,
}

// Slab intersection returns the first contact along a finite segment.
fn contact(p: Vec2, v: Vec2, b: Rect2, r: f32) -> Option<f32> {
    let mut lo = 0f32;
    let mut hi = 1f32;
    for i in 0..2 {
        let a = b.min[i] - r - p[i];
        let z = b.max[i] + r - p[i];
        if v[i] == 0. {
            if a > 0. || z < 0. {
                return None;
            }
            continue;
        }
        let (a, z) = (a / v[i], z / v[i]);
        lo = lo.max(a.min(z));
        hi = hi.min(a.max(z));
        if lo > hi {
            return None;
        }
    }
    Some(lo)
}
pub(super) fn trace(
    dataflow: &Dataflow,
    p: Vec2,
    v: Vec2,
    owner: Option<InteractionTarget>,
    rider: Option<InteractionTarget>,
    multi: bool,
) -> (bool, Vec<InteractionTarget>) {
    let r = 0.06;
    let area = Rect2::new(p.min(p + v) - Vec2::splat(r), p.max(p + v) + Vec2::splat(r));
    let wall = dataflow
        .find_block_with_collision_rect(area)
        .filter_map(|&id| {
            let b = dataflow.get_block(id).ok()?;
            contact(
                p,
                v,
                dataflow
                    .get_block_archetype(b.archetype_id)
                    .ok()?
                    .collision_rect(b.coord)?,
                r,
            )
        })
        .fold(f32::INFINITY, f32::min);
    let mut hits: Vec<_> = dataflow
        .find_entity_with_collision_rect(area)
        .filter_map(|&id| {
            let target = InteractionTarget::new(dataflow, 3, id)?;
            if owner == Some(target) || Some(target) == rider {
                return None;
            }
            let e = dataflow.get_entity(id).ok()?;
            let d = contact(
                p,
                v,
                dataflow
                    .get_entity_archetype(e.archetype_id)
                    .ok()?
                    .collision_rect(e.coord)?,
                r,
            )?;
            (d < wall).then_some((d, target))
        })
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id().cmp(&b.1.id())));
    if !multi {
        hits.truncate(1)
    }
    (
        wall.is_finite() || !hits.is_empty(),
        hits.into_iter().map(|x| x.1).collect(),
    )
}
impl CombatResource {
    pub fn remove(&mut self, target: InteractionTarget) {
        self.hp.remove(&target);
        self.impulse.remove(&target);
        self.swings.retain_mut(|attack| {
            attack.hit.remove(&target);
            attack.owner != target
        });
        self.projectiles.remove(target);
    }
    pub fn heal(&mut self, target: InteractionTarget) {
        self.hp.remove(&target);
    }
    pub fn health(&self, target: InteractionTarget) -> i32 {
        *self.hp.get(&target).unwrap_or(&100)
    }
    pub fn swing(&mut self, owner: InteractionTarget, dir: Vec2) {
        self.swings.push(MeleeData {
            owner,
            dir,
            elapsed: 0.,
            hit: HashSet::new(),
        })
    }

    pub fn process(
        &mut self,
        dataflow: &mut Dataflow,
        delta_secs: f32,
        rider: Option<InteractionTarget>,
    ) -> Vec<EntityId> {
        let mut expired = Vec::new();
        let mut damage = vec![];
        self.swings.retain_mut(|attack| {
            if !attack.owner.valid(dataflow) {
                return false;
            }
            let p = dataflow.get_entity(attack.owner.id()).unwrap().coord + Vec2::Y * 0.5;
            let start = (attack.elapsed / 0.25).min(1.);
            attack.elapsed += delta_secs;
            let end = (attack.elapsed / 0.25).min(1.);
            let n = ((end - start) * 64.).ceil().max(1.) as usize;
            for i in 0..=n {
                let angle = (start + (end - start) * i as f32 / n as f32 - 0.5) * 2.4;
                let dir = Vec2::from_angle(angle).rotate(attack.dir);
                for target in trace(dataflow, p, dir * 2.5, Some(attack.owner), rider, true).1 {
                    if attack.hit.insert(target) {
                        damage.push((target, dir))
                    }
                }
            }
            end < 1.
        });
        self.projectiles
            .process(dataflow, delta_secs, rider, &mut damage, &mut expired);
        for (target, dir) in damage {
            if !target.valid(dataflow) {
                continue;
            }
            let hp = self.hp.entry(target).or_insert(100);
            if *hp <= 0 {
                continue;
            }
            *hp -= 35;
            if *hp <= 0 {
                expired.push(target.id());
            } else {
                *self.impulse.entry(target).or_default() += dir * 8.;
            }
        }
        self.hp.retain(|target, _| target.valid(dataflow));
        self.impulse.retain(|target, v| {
            if !target.valid(dataflow) {
                return false;
            }
            let e = dataflow.get_entity(target.id()).unwrap();
            let decay = (-6. * delta_secs).exp();
            let dest = movement::limit_movement(dataflow, e, e.coord + *v * ((1. - decay) / 6.));
            let _ = movement::move_entity(dataflow, target.id(), dest);
            *v *= decay;
            v.length_squared() > 0.001
        });
        expired
    }
    pub fn restore(&mut self, id: EntityId) {
        self.hp.insert(InteractionTarget::Entity(id), 1);
    }
}
#[test]
fn segment_hits_thin_obstacles() {
    let b = Rect2::new(Vec2::ONE, Vec2::new(1.01, 2.));
    assert_eq!(contact(Vec2::Y, Vec2::X * 100., b, 0.), Some(0.01));
    assert_eq!(contact(Vec2::ZERO, Vec2::X * 100., b, 0.), None);
    assert_eq!(contact(Vec2::ONE, Vec2::ZERO, b, 0.), Some(0.));
}
