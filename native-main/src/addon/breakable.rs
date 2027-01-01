use native_core as core;

use crate::addon::{CommandError, item_entity, particle, selection};

#[derive(Clone)]
pub struct TileHarvest {
    pub replacement: u16,
    pub drop: Option<core::dataflow::ItemStack>,
}

pub struct BreakableResource {
    tiles: ahash::AHashMap<u16, TileHarvest>,
    blocks: ahash::AHashMap<u16, Option<core::dataflow::ItemStack>>,
}

impl BreakableResource {
    pub fn new(
        tiles: ahash::AHashMap<u16, TileHarvest>,
        blocks: ahash::AHashMap<u16, Option<core::dataflow::ItemStack>>,
    ) -> Self {
        Self { tiles, blocks }
    }

    pub fn tile(&self, archetype_id: u16) -> Option<&TileHarvest> {
        self.tiles.get(&archetype_id)
    }

    pub fn block(&self, archetype_id: u16) -> Option<Option<core::dataflow::ItemStack>> {
        self.blocks.get(&archetype_id).copied()
    }

    #[cfg(test)]
    pub fn tiles(&self) -> &ahash::AHashMap<u16, TileHarvest> {
        &self.tiles
    }

    #[cfg(test)]
    pub fn blocks(&self) -> &ahash::AHashMap<u16, Option<core::dataflow::ItemStack>> {
        &self.blocks
    }
}

impl core::dataflow::Resource for BreakableResource {}

pub struct BreakableSystem;

impl BreakableSystem {
    pub fn break_target(
        f: &mut core::dataflow::Dataflow,
        s: selection::Selection,
    ) -> Result<(), CommandError> {
        let coord = (s.rect.min + s.rect.max) * 0.5;
        let scatter = matches!(s.target, selection::Target::Block(..));
        let item = match &s.target {
            selection::Target::Tile(_, info) => info.drop,
            selection::Target::Block(_, item) => *item,
            selection::Target::View => return Err("Cannot harvest this target".into()),
        };

        // Reserve the drop before changing the terrain. Roll it back on rejection.
        let drop = if let Some(item) = item {
            let Ok(id) = item_entity::ItemEntitySystem::spawn(f, coord, item) else {
                return Err("Failed to spawn item".into());
            };
            Some(id)
        } else {
            None
        };

        let removed = match s.target {
            selection::Target::Tile(id, info) => f.remove_tile(id).is_ok_and(|tile| {
                if f.insert_tile(core::dataflow::Tile {
                    coord: tile.coord,
                    archetype_id: info.replacement,
                    ..Default::default()
                })
                .is_ok()
                {
                    true
                } else {
                    f.insert_tile(tile).expect("restore harvested tile");
                    false
                }
            }),
            selection::Target::Block(id, _) => f.remove_block(id).is_ok(),
            selection::Target::View => false,
        };

        if !removed {
            if let Some(id) = drop {
                let _ = f.remove_entity(id);
            }
            return Err("Cannot harvest this target".into());
        }

        if scatter {
            particle::ParticleSystem::scatter(f, s.rect)
        } else {
            let _ = particle::ParticleSystem::spawn(f, coord);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use glam::*;
    use native_core as core;

    use crate::addon::{breakable, inventory, item_entity, particle, player, selection};

    #[test]
    fn small_block_emits_one_particle() {
        check_harvest(IVec2::ONE, core::Rect2::new(Vec2::ZERO, Vec2::ONE), 1);
    }

    #[test]
    fn oak_emits_six_particles_across_the_sprite_and_one_drop() {
        check_harvest(
            IVec2::new(4, 2),
            core::Rect2::new(Vec2::new(-2.0, 0.0), Vec2::new(2.0, 6.0)),
            6,
        );
    }

    fn check_harvest(size: IVec2, hint_rect: core::Rect2, count: usize) {
        let mut f = core::dataflow::Dataflow::new(core::dataflow::DataflowInfo {
            tile_field: core::dataflow::TileFieldInfo { tiles: vec![] },
            block_field: core::dataflow::BlockFieldInfo {
                blocks: vec![core::dataflow::BlockInfo {
                    display_name: String::new(),
                    description: String::new(),
                    size,
                    hint_rect,
                    collision_rect: None,
                    y_sorting: false,
                }],
            },
            entity_field: core::dataflow::EntityFieldInfo {
                entities: vec![
                    core::dataflow::EntityInfo {
                        display_name: String::new(),
                        description: String::new(),
                        hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                        collision_rect: None,
                        y_sorting: false
                    };
                    3
                ],
            },
            item_storage: core::dataflow::ItemStorageInfo {
                inventories: vec![
                    core::dataflow::InventoryInfo {
                        kind: core::dataflow::ItemKind::Solid,
                        max_variety: 32,
                        max_stack: 64,
                    };
                    2
                ],
                items: vec![core::dataflow::ItemInfo {
                    kind: core::dataflow::ItemKind::Solid,
                    display_name: String::new(),
                    description: String::new(),
                }],
            },
            event_handlers: core::dataflow::EventHandlers {
                tiles: vec![],
                blocks: vec![std::rc::Rc::new(())],
                entities: vec![
                    std::rc::Rc::new(player::PlayerEventHandler),
                    std::rc::Rc::new(item_entity::ItemEntityEventHandler),
                    std::rc::Rc::new(particle::ParticleEventHandler),
                ],
            },
        });
        f.insert_resources(player::PlayerResource::new(player::PlayerSettings {
            spawn: [0.0; 2],
            speed: 2.0,
        }))
        .unwrap();
        f.insert_resources(inventory::InventoryResource::new(vec![]))
            .unwrap();
        f.insert_resources(item_entity::ItemEntityResource::new(
            1,
            item_entity::DropSettings {
                attraction_radius: 2.0,
                attraction_speed: 10.0,
                pickup_radius: 0.5,
            },
        ))
        .unwrap();
        f.insert_resources(particle::ParticleResource::new(
            2,
            particle::ParticleSettings {
                lifetime_seconds: 0.333,
                scatter_density: 0.25,
            },
        ))
        .unwrap();
        f.insert_resources(breakable::BreakableResource::new(
            ahash::AHashMap::new(),
            [(
                0,
                Some(core::dataflow::ItemStack {
                    archetype_id: 0,
                    amount: 1,
                }),
            )]
            .into_iter()
            .collect(),
        ))
        .unwrap();
        f.insert_inventories(core::dataflow::InventoryOwner::Global, &[0])
            .unwrap();
        let player = f.insert_entity(core::dataflow::Entity::default()).unwrap();
        let coord = IVec2::new(-40, 0);
        f.insert_block(core::dataflow::Block {
            coord,
            ..Default::default()
        })
        .unwrap();
        let bounds = hint_rect + coord.as_vec2();
        let center = (bounds.min + bounds.max) * 0.5;
        let target =
            selection::SelectionSystem::select(&f, selection::SelectionMode::Block, center)
                .unwrap();
        assert_eq!(
            breakable::BreakableSystem::break_target(&mut f, target),
            Ok(())
        );
        let particles = f.find_resources::<particle::ParticleResource>().unwrap();
        let drops = f
            .find_resources::<item_entity::ItemEntityResource>()
            .unwrap();
        let effects: Vec<_> = particles.borrow().unwrap().ids().collect();
        assert_eq!(effects.len(), count);
        assert_eq!(drops.borrow().unwrap().len(), 1);
        let drop = drops.borrow().unwrap().iter().next().unwrap().0;
        particle::ParticleSystem::process(&mut f, 0.3);
        item_entity::ItemEntitySystem::process(&mut f, 0.3);
        for &id in &effects {
            let e = f.get_entity(id).unwrap();
            assert_eq!(e.archetype_id, 2);
            assert!(e.coord.cmpge(bounds.min).all() && e.coord.cmplt(bounds.max).all());
        }
        particle::ParticleSystem::process(&mut f, 0.04);
        item_entity::ItemEntitySystem::process(&mut f, 0.04);
        assert!(effects.iter().all(|&id| f.get_entity(id).is_err()));
        assert!(particles.borrow().unwrap().is_empty());
        assert_eq!(f.get_entity(drop).unwrap().coord, center);
        assert!(drops.borrow().unwrap().contains(drop));
        let other = particle::ParticleSystem::spawn(&mut f, center).unwrap();
        f.move_entity(player, center + Vec2::X).unwrap();
        particle::ParticleSystem::process(&mut f, 0.1);
        item_entity::ItemEntitySystem::process(&mut f, 0.1);
        assert!(f.get_entity(drop).is_err());
        assert!(particles.borrow().unwrap().contains(other));
        assert!(drops.borrow().unwrap().is_empty());
        let events = inventory::drain_events(&f);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].archetype_id, events[0].amount), (0, 1));
        assert!(inventory::drain_events(&f).is_empty());
        assert_eq!(
            f.get_item_amount(inventory::global(&f).unwrap(), 0)
                .unwrap(),
            1
        );
    }
}
