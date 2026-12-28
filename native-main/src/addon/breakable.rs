use super::{ItemEntitySystem, ParticleSystem, selection::Target};
use ahash::AHashMap;
#[cfg(test)]
use native_core::Vec2;
use native_core::dataflow::*;

#[derive(Clone)]
pub(super) struct TileHarvest {
    pub replacement: u16,
    pub drop: Option<ItemStack>,
}

pub(super) struct BreakableResource {
    pub tiles: AHashMap<u16, TileHarvest>,
    pub blocks: AHashMap<u16, Option<ItemStack>>,
}

impl Resource for BreakableResource {}

pub struct BreakableSystem;
impl BreakableSystem {
    pub(super) fn harvest(
        f: &mut Dataflow,
        s: super::selection::Selection,
    ) -> Result<(), super::CommandError> {
        let coord = (s.rect.min + s.rect.max) * 0.5;
        let scatter = matches!(s.target, Target::Block(..));
        let item = match &s.target {
            Target::Tile(_, info) => info.drop,
            Target::Block(_, item) => *item,
            Target::View => return Err("Cannot harvest this target".into()),
        };
        // Reserve the drop before changing the terrain. Roll it back on rejection.
        let drop = if let Some(item) = item {
            let Ok(id) = ItemEntitySystem::spawn(f, coord, item) else {
                return Err("Failed to spawn item".into());
            };
            Some(id)
        } else {
            None
        };
        let removed = match s.target {
            Target::Tile(id, info) => f.remove_tile(id).is_ok_and(|tile| {
                if f.insert_tile(Tile {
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
            Target::Block(id, _) => f.remove_block(id).is_ok(),
            Target::View => false,
        };
        if !removed {
            if let Some(id) = drop {
                let _ = f.remove_entity(id);
            }
            return Err("Cannot harvest this target".into());
        }

        if scatter {
            ParticleSystem::scatter(f, s.rect)
        } else {
            let _ = ParticleSystem::spawn(f, coord);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon::{
        PlayerResource, PlayerSettings,
        item_entity::{DropSettings, ItemEntityEventHandler, ItemEntityResource},
        particle::{ParticleEventHandler, ParticleResource, ParticleSettings},
    };
    use native_core::{self as core, Rect2};
    use std::rc::Rc;

    #[test]
    fn small_block_emits_one_particle() {
        check_harvest(core::IVec2::ONE, Rect2::new(Vec2::ZERO, Vec2::ONE), 1);
    }

    #[test]
    fn oak_emits_six_particles_across_the_sprite_and_one_drop() {
        check_harvest(
            core::IVec2::new(4, 2),
            Rect2::new(Vec2::new(-2.0, 0.0), Vec2::new(2.0, 6.0)),
            6,
        );
    }

    fn check_harvest(size: core::IVec2, hint_rect: Rect2, count: usize) {
        let mut f = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            block_field: BlockFieldInfo {
                blocks: vec![BlockInfo {
                    display_name: String::new(),
                    description: String::new(),
                    size,
                    hint_rect,
                    collision_rect: None,
                    y_sorting: false,
                }],
            },
            entity_field: EntityFieldInfo {
                entities: vec![
                    EntityInfo {
                        display_name: String::new(),
                        description: String::new(),
                        hint_rect: Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                        collision_rect: None,
                        y_sorting: false
                    };
                    3
                ],
            },
            item_storage: ItemStorageInfo {
                inventories: vec![
                    InventoryInfo {
                        kind: ItemKind::Solid,
                        max_variety: 32,
                        max_stack: 64,
                    };
                    2
                ],
                items: vec![ItemInfo {
                    kind: ItemKind::Solid,
                    display_name: String::new(),
                    description: String::new(),
                }],
            },
            event_handlers: EventHandlers {
                tiles: vec![],
                blocks: vec![Rc::new(())],
                entities: vec![
                    Rc::new(super::super::PlayerEventHandler),
                    Rc::new(ItemEntityEventHandler),
                    Rc::new(ParticleEventHandler),
                ],
            },
        });
        f.insert_resources(PlayerResource::new(PlayerSettings {
            spawn: [0.0; 2],
            speed: 2.0,
        }))
        .unwrap();
        f.insert_resources(crate::addon::inventory::InventoryResource::new(vec![]))
            .unwrap();
        f.insert_resources(ItemEntityResource::new(
            1,
            DropSettings {
                attraction_radius: 2.0,
                attraction_speed: 10.0,
                pickup_radius: 0.5,
            },
        ))
        .unwrap();
        f.insert_resources(ParticleResource::new(
            2,
            ParticleSettings {
                lifetime_seconds: 0.333,
                scatter_density: 0.25,
            },
        ))
        .unwrap();
        f.insert_resources(BreakableResource {
            tiles: AHashMap::new(),
            blocks: [(
                0,
                Some(ItemStack {
                    archetype_id: 0,
                    amount: 1,
                }),
            )]
            .into_iter()
            .collect(),
        })
        .unwrap();
        f.insert_inventories(InventoryOwner::Global, &[0]).unwrap();
        let player = f.insert_entity(Entity::default()).unwrap();
        let coord = core::IVec2::new(-40, 0);
        f.insert_block(Block {
            coord,
            ..Default::default()
        })
        .unwrap();
        let bounds = hint_rect + coord.as_vec2();
        let center = (bounds.min + bounds.max) * 0.5;
        assert_eq!(
            crate::addon::SelectionSystem::harvest(&mut f, 2, center),
            Ok(())
        );
        let particles = f.find_resources::<ParticleResource>().unwrap();
        let drops = f.find_resources::<ItemEntityResource>().unwrap();
        let effects: Vec<_> = particles
            .borrow()
            .unwrap()
            .particles
            .keys()
            .copied()
            .collect();
        assert_eq!(effects.len(), count);
        assert_eq!(drops.borrow().unwrap().drops.len(), 1);
        let drop = *drops.borrow().unwrap().drops.keys().next().unwrap();
        ParticleSystem::process(&mut f, 0.3);
        ItemEntitySystem::process(&mut f, 0.3);
        for &id in &effects {
            let e = f.get_entity(id).unwrap();
            assert_eq!(e.archetype_id, 2);
            assert!(e.coord.cmpge(bounds.min).all() && e.coord.cmplt(bounds.max).all());
        }
        ParticleSystem::process(&mut f, 0.04);
        ItemEntitySystem::process(&mut f, 0.04);
        assert!(effects.iter().all(|&id| f.get_entity(id).is_err()));
        assert!(particles.borrow().unwrap().particles.is_empty());
        assert_eq!(f.get_entity(drop).unwrap().coord, center);
        assert!(drops.borrow().unwrap().drops.contains_key(&drop));
        let other = ParticleSystem::spawn(&mut f, center).unwrap();
        f.move_entity(player, center + Vec2::X).unwrap();
        ParticleSystem::process(&mut f, 0.1);
        ItemEntitySystem::process(&mut f, 0.1);
        assert!(f.get_entity(drop).is_err());
        assert!(particles.borrow().unwrap().particles.contains_key(&other));
        assert!(drops.borrow().unwrap().drops.is_empty());
        let events = crate::addon::inventory::drain_events(&f);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].archetype_id, events[0].amount), (0, 1));
        assert!(crate::addon::inventory::drain_events(&f).is_empty());
        assert_eq!(
            f.get_item_amount(crate::addon::inventory::global(&f).unwrap(), 0)
                .unwrap(),
            1
        );
    }
}
