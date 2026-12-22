use super::{ItemEntitySystem, ParticleSystem, SelectionSystem, selection::Target};
use ahash::AHashMap;
use native_core::{self as core, Vec2, dataflow::*};

#[derive(Clone, Copy)]
pub(super) struct BreakableInfo {
    pub(super) name: &'static str,
    pub(super) drop_item: Option<u16>,
}

struct BreakableResource {
    dirt: u16,
    grass: u16,
    grass_item: u16,
    blocks: AHashMap<u16, BreakableInfo>,
}

impl Resource for BreakableResource {}

pub struct BreakableSystem;
impl BreakableSystem {
    pub fn register(b: &mut core::ContextBuilder) {
        b.add_resource(|reg| BreakableResource {
            grass_item: reg.get("item_grass"),
            dirt: reg.get("tile_dirt"),
            grass: reg.get("tile_grass"),
            blocks: [
                (
                    "block_fallenleaves",
                    "落ち葉",
                    Some(reg.get("item_fallenleaves")),
                ),
                ("block_mixgrass", "雑草", None),
                ("block_dandelion", "タンポポ", None),
                ("block_mixpebbles", "小石", Some(reg.get("item_mixpebbles"))),
                ("block_oaktree", "オークの木", Some(reg.get("item_wood"))),
            ]
            .into_iter()
            .map(|(k, n, i)| {
                (
                    reg.get(k),
                    BreakableInfo {
                        name: n,
                        drop_item: i,
                    },
                )
            })
            .collect(),
        });
    }
    pub(super) fn is_grass(f: &Dataflow, kind: u16) -> bool {
        f.find_resources::<BreakableResource>()
            .unwrap()
            .borrow()
            .unwrap()
            .grass
            == kind
    }
    pub(super) fn block(f: &Dataflow, kind: u16) -> Option<BreakableInfo> {
        f.find_resources::<BreakableResource>()
            .unwrap()
            .borrow()
            .unwrap()
            .blocks
            .get(&kind)
            .copied()
    }

    pub fn harvest(f: &mut Dataflow, mode: i32, p: Vec2) -> &'static str {
        let Some(s) = SelectionSystem::select(f, mode, p) else {
            return "対象がありません";
        };
        let cell = f.find_resources::<BreakableResource>().unwrap();
        let (dirt, grass) = {
            let r = cell.borrow().unwrap();
            (r.dirt, r.grass_item)
        };
        let coord = (s.rect.min + s.rect.max) * 0.5;
        let scatter = matches!(s.target, Target::Block(..));
        let key = match &s.target {
            Target::Grass(_) => Some(grass),
            Target::Block(_, k) => *k,
            Target::View => return "採集できません",
        };
        // Reserve the drop before changing the terrain. Roll it back on rejection.
        let drop = if let Some(k) = key {
            let Ok(id) = ItemEntitySystem::spawn(
                f,
                coord,
                Item {
                    archetype_id: k,
                    amount: 1,
                },
            ) else {
                return "生成できません";
            };
            Some(id)
        } else {
            None
        };
        let removed = match s.target {
            Target::Grass(id) => f.remove_tile(id).is_ok_and(|tile| {
                if f.insert_tile(Tile {
                    coord: tile.coord,
                    archetype_id: dirt,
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
            return "採集できません";
        }

        if scatter {
            ParticleSystem::scatter(f, s.rect)
        } else {
            let _ = ParticleSystem::spawn(f, coord);
        }
        ""
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon::{
        PlayerResource, PlayerSystem,
        item_entity::{ItemEntityEventHandler, ItemEntityResource},
        particle::{ParticleEventHandler, ParticleResource},
    };
    use native_core::Rect2;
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
                items: vec![ItemInfo {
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
        f.insert_resources(PlayerResource::new()).unwrap();
        f.insert_resources(ItemEntityResource::new(1)).unwrap();
        f.insert_resources(ParticleResource::new(2)).unwrap();
        f.insert_resources(BreakableResource {
            dirt: 0,
            grass: 1,
            grass_item: 0,
            blocks: [(
                0,
                BreakableInfo {
                    name: "tree",
                    drop_item: Some(0),
                },
            )]
            .into_iter()
            .collect(),
        })
        .unwrap();
        let player = f.insert_entity(Entity::default()).unwrap();
        let coord = core::IVec2::new(-40, 0);
        f.insert_block(Block {
            coord,
            ..Default::default()
        })
        .unwrap();
        let bounds = hint_rect + coord.as_vec2();
        let center = (bounds.min + bounds.max) * 0.5;
        assert_eq!(BreakableSystem::harvest(&mut f, 2, center), "");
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
        assert_eq!(
            f.get_item_amount(PlayerSystem::inventory(&f).unwrap(), 0)
                .unwrap(),
            1
        );
    }
}
