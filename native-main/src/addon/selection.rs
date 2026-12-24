use super::{
    breakable::{BreakableResource, TileHarvest},
    item_entity::ItemEntityResource,
    particle::ParticleResource,
};
use godot::prelude::{VarDictionary, Vector2, vdict};
use native_core::{Rect2, Vec2, dataflow::*};

pub(super) enum Target {
    Tile(TileId, TileHarvest),
    Block(BlockId, Option<Item>),
    View,
}

pub(super) struct Selection {
    title: String,
    pub(super) rect: Rect2,
    pub(super) target: Target,
}

pub struct SelectionSystem;
impl SelectionSystem {
    pub(super) fn select(f: &Dataflow, mode: i32, p: Vec2) -> Option<Selection> {
        let c = p.floor().as_ivec2();
        match mode {
            1 => {
                let id = *f.find_tile_with_point(c)?;
                let t = f.get_tile(id).ok()?;
                let archetype = f.get_tile_archetype(t.archetype_id).ok()?;
                let harvest = f.find_resources::<BreakableResource>().ok()?;
                let target = harvest
                    .borrow()
                    .ok()?
                    .tiles
                    .get(&t.archetype_id)
                    .map_or(Target::View, |info| Target::Tile(id, info.clone()));
                Some(Selection {
                    title: archetype.display_name.clone(),
                    rect: Rect2::new(c.as_vec2(), c.as_vec2() + Vec2::ONE),
                    target,
                })
            }
            2 => {
                let id = *f
                    .find_block_with_point(c)
                    .or_else(|| f.find_block_with_hint_point(p).min())?;
                let b = f.get_block(id).ok()?;
                let archetype = f.get_block_archetype(b.archetype_id).ok()?;
                let harvest = f.find_resources::<BreakableResource>().ok()?;
                let target = harvest
                    .borrow()
                    .ok()?
                    .blocks
                    .get(&b.archetype_id)
                    .map_or(Target::View, |drop| Target::Block(id, drop.clone()));
                Some(Selection {
                    title: archetype.display_name.clone(),
                    rect: archetype.hint_rect(b.coord),
                    target,
                })
            }
            3 => {
                let drops = f.find_resources::<ItemEntityResource>().ok()?;
                let drops = drops.borrow().ok()?;
                let particles = f.find_resources::<ParticleResource>().ok()?;
                let particle_kind = particles.borrow().ok()?.archetype_id;
                f.find_entity_with_hint_point(p)
                    .filter_map(|id| {
                        let e = f.get_entity(*id).ok()?;
                        let archetype = f.get_entity_archetype(e.archetype_id).ok()?;
                        let title = if let Some(item) = drops.drops.get(id) {
                            f.get_item_archetype(item.archetype_id)
                                .ok()?
                                .display_name
                                .clone()
                        } else if e.archetype_id == particle_kind
                            || e.archetype_id == drops.archetype_id
                        {
                            return None;
                        } else {
                            archetype.display_name.clone()
                        };
                        Some((
                            e.coord.distance_squared(p),
                            Selection {
                                title,
                                rect: archetype.hint_rect(e.coord),
                                target: Target::View,
                            },
                        ))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, s)| s)
            }
            _ => None,
        }
    }

    pub fn inspect(f: &Dataflow, mode: i32, p: Vec2) -> VarDictionary {
        let Some(s) = Self::select(f, mode, p) else {
            return Default::default();
        };
        let v = |p: Vec2| Vector2::new(p.x, p.y);
        vdict! {"title"=>s.title.as_str(),"min"=>v(s.rect.min),"max"=>v(s.rect.max),"harvest"=>!matches!(s.target,Target::View)}
    }
}
