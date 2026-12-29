use glam::*;
use native_core as core;

use crate::addon::{CommandError, breakable, item_entity, particle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Tile = 1,
    Block = 2,
    Entity = 3,
}

pub enum Target {
    Tile(core::dataflow::TileId, breakable::TileHarvest),
    Block(core::dataflow::BlockId, Option<core::dataflow::ItemStack>),
    View,
}

pub struct Selection {
    pub title: String,
    pub rect: core::Rect2,
    pub target: Target,
}

impl Selection {
    pub fn is_harvestable(&self) -> bool {
        !matches!(self.target, Target::View)
    }
}

pub struct SelectionSystem;

impl SelectionSystem {
    pub fn harvest(
        f: &mut core::dataflow::Dataflow,
        mode: SelectionMode,
        p: Vec2,
    ) -> Result<(), CommandError> {
        let Some(s) = SelectionSystem::select(f, mode, p) else {
            return Err(CommandError::NotFound("Target not found"));
        };
        breakable::BreakableSystem::harvest(f, s)
    }

    pub fn select(
        flow: &core::dataflow::Dataflow,
        mode: SelectionMode,
        position: Vec2,
    ) -> Option<Selection> {
        let coord = position.floor().as_ivec2();

        match mode {
            SelectionMode::Tile => {
                let id = *flow.find_tile_with_point(coord)?;
                let t = flow.get_tile(id).ok()?;
                let archetype = flow.get_tile_archetype(t.archetype_id).ok()?;
                let harvest = flow.find_resources::<breakable::BreakableResource>().ok()?;
                let target = harvest
                    .borrow()
                    .ok()?
                    .tile(t.archetype_id)
                    .map_or(Target::View, |info| Target::Tile(id, info.clone()));
                Some(Selection {
                    title: archetype.display_name.clone(),
                    rect: core::Rect2::new(coord.as_vec2(), coord.as_vec2() + Vec2::ONE),
                    target,
                })
            }
            SelectionMode::Block => {
                let id = *flow
                    .find_block_with_point(coord)
                    .or_else(|| flow.find_block_with_hint_point(position).min())?;
                let b = flow.get_block(id).ok()?;
                let archetype = flow.get_block_archetype(b.archetype_id).ok()?;
                let harvest = flow.find_resources::<breakable::BreakableResource>().ok()?;
                let target = harvest
                    .borrow()
                    .ok()?
                    .block(b.archetype_id)
                    .map_or(Target::View, |drop| Target::Block(id, drop));
                Some(Selection {
                    title: archetype.display_name.clone(),
                    rect: archetype.hint_rect(b.coord),
                    target,
                })
            }
            SelectionMode::Entity => {
                let drops = flow
                    .find_resources::<item_entity::ItemEntityResource>()
                    .ok()?;
                let drops = drops.borrow().ok()?;

                let particles = flow.find_resources::<particle::ParticleResource>().ok()?;
                let particle_kind = particles.borrow().ok()?.archetype_id();

                flow.find_entity_with_hint_point(position)
                    .filter_map(|id| {
                        let e = flow.get_entity(*id).ok()?;
                        let archetype = flow.get_entity_archetype(e.archetype_id).ok()?;
                        let title = if let Some(item) = drops.get(*id) {
                            flow.get_item_archetype(item.archetype_id)
                                .ok()?
                                .display_name
                                .clone()
                        } else if e.archetype_id == particle_kind
                            || e.archetype_id == drops.archetype_id()
                        {
                            return None;
                        } else {
                            archetype.display_name.clone()
                        };
                        Some((
                            e.coord.distance_squared(position),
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
        }
    }
}
