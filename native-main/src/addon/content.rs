use super::{
    PlayerResource,
    inventory::{self, ITEMS},
};
use ahash::AHashMap;
use godot::prelude::{VarDictionary, Vector2, load, vdict};
use native_core::{self as core, Rect2, Vec2, dataflow::*};
use rand::RngExt;

#[cfg_attr(test, derive(Default))]
struct Content {
    dirt: u16,
    grass: u16,
    blocks: AHashMap<u16, (&'static str, Option<u16>)>,
    actors: AHashMap<u16, &'static str>,
    ids: [u16; ITEMS.len()],
    grass_item: u16,
    package: u16,
    effect: u16,
    drops: AHashMap<EntityId, Item>,
    particles: AHashMap<EntityId, f32>,
}
impl Resource for Content {}

struct Cleanup;
impl EventHandler<EntityId> for Cleanup {
    fn on_remove(&self, f: &mut Dataflow, id: EntityId) {
        let cell = f.find_resources::<Content>().unwrap();
        let mut r = cell.borrow_mut().unwrap();
        r.drops.remove(&id);
        r.particles.remove(&id);
    }
}

pub fn register(b: &mut core::ContextBuilder) {
    for (key, half_size, images) in [
        ("entity_package", 0.3, vec!["res://images/package.webp"]),
        (
            "entity_particle",
            1.0,
            vec!["res://images/break_0.webp", "res://images/break_1.webp"],
        ),
    ] {
        b.add_entity(key.into(), move |_| core::EntityInfo {
            display_name: key.into(),
            sprites: vec![core::SpriteInfo {
                images: images.iter().map(|path| load(*path)).collect(),
                step_tick: 4,
                is_loop: false,
            }],
            rendering_rect: Rect2::new(Vec2::splat(-half_size), Vec2::splat(half_size)),
            y_sorting: true,
            event_handler: core::EventHandler::new(Cleanup),
            ..Default::default()
        });
    }
    b.add_resource(|reg| {
        let ids = ITEMS.map(|(k, ..)| reg.get(k));
        Content {
            ids,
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
            .map(|(k, n, i)| (reg.get(k), (n, i)))
            .collect(),
            actors: [
                ("entity_player", "プレイヤー"),
                ("entity_cow", "牛"),
                ("entity_chicken", "鶏"),
                ("entity_sheep", "羊"),
                ("entity_pig", "豚"),
                ("entity_bird", "鳥"),
            ]
            .into_iter()
            .map(|(k, n)| (reg.get(k), n))
            .collect(),
            package: reg.get("entity_package"),
            effect: reg.get("entity_particle"),
            drops: Default::default(),
            particles: Default::default(),
        }
    });
}

pub fn catalog(f: &Dataflow) -> VarDictionary {
    let mut result = VarDictionary::new();
    let ids = f.find_resources::<Content>().unwrap().borrow().unwrap().ids;
    for (id, (_, title, icon, description)) in ids.into_iter().zip(ITEMS) {
        let path = format!("res://images/{}.webp", icon);
        result.set(
            id,
            &vdict! {"title"=>title,"image"=>path.as_str(),"description"=>description},
        );
    }
    result
}

pub fn location(f: &Dataflow) -> Option<Vec2> {
    let id = f
        .find_resources::<PlayerResource>()
        .ok()?
        .borrow()
        .ok()?
        .current?;
    Some(f.get_entity(id).ok()?.coord)
}

enum Target {
    Grass(TileId),
    Block(BlockId, Option<u16>),
    View,
}
struct Selection {
    title: String,
    rect: Rect2,
    target: Target,
}
fn select(f: &Dataflow, mode: i32, p: Vec2) -> Option<Selection> {
    let cell = f.find_resources::<Content>().ok()?;
    let r = cell.borrow().ok()?;
    let c = p.floor().as_ivec2();
    match mode {
        1 => {
            let id = *f.find_tile_with_point(c)?;
            let t = f.get_tile(id).ok()?;
            let grass = t.archetype_id == r.grass;
            Some(Selection {
                title: if grass { "草地" } else { "土" }.into(),
                rect: Rect2::new(c.as_vec2(), c.as_vec2() + Vec2::ONE),
                target: if grass {
                    Target::Grass(id)
                } else {
                    Target::View
                },
            })
        }
        2 => {
            let id = *f
                .find_block_with_point(c)
                .or_else(|| f.find_block_with_hint_point(p).min())?;
            let b = f.get_block(id).ok()?;
            let rect = f
                .get_block_archetype(b.archetype_id)
                .ok()?
                .hint_rect(b.coord);
            let (title, target) = if let Some(&(name, drop)) = r.blocks.get(&b.archetype_id) {
                (name, Target::Block(id, drop))
            } else {
                let defs = f
                    .find_resources::<super::automation::AutomationResource>()
                    .ok()?;
                let name = defs
                    .borrow()
                    .ok()?
                    .catalog
                    .iter()
                    .find(|(k, _)| *k == b.archetype_id)?
                    .1;
                (name, Target::View)
            };
            Some(Selection {
                title: title.into(),
                rect,
                target,
            })
        }
        3 => f
            .find_entity_with_hint_point(p)
            .filter_map(|id| {
                let e = f.get_entity(*id).ok()?;
                let title = if let Some(item) = r.drops.get(id) {
                    f.get_item_archetype(item.archetype_id)
                        .ok()?
                        .display_name
                        .clone()
                } else {
                    r.actors.get(&e.archetype_id)?.to_string()
                };
                Some((
                    e.coord.distance_squared(p),
                    Selection {
                        title,
                        rect: f
                            .get_entity_archetype(e.archetype_id)
                            .ok()?
                            .hint_rect(e.coord),
                        target: Target::View,
                    },
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s)| s),
        _ => None,
    }
}

pub fn inspect(f: &Dataflow, mode: i32, p: Vec2) -> VarDictionary {
    let Some(s) = select(f, mode, p) else {
        return Default::default();
    };
    let v = |p: Vec2| Vector2::new(p.x, p.y);
    vdict! {"title"=>s.title.as_str(),"min"=>v(s.rect.min),"max"=>v(s.rect.max),"harvest"=>!matches!(s.target,Target::View)}
}

pub fn harvest(f: &mut Dataflow, mode: i32, p: Vec2) -> &'static str {
    let Some(s) = select(f, mode, p) else {
        return "対象がありません";
    };
    let cell = f.find_resources::<Content>().unwrap();
    let (dirt, grass, package, effect) = {
        let r = cell.borrow().unwrap();
        (r.dirt, r.grass_item, r.package, r.effect)
    };
    let coord = (s.rect.min + s.rect.max) * 0.5;
    let spawn = |kind| Entity {
        coord,
        archetype_id: kind,
        tick: f.get_tick() as u32,
        variant: 0,
    };
    let package = spawn(package);
    let effect = spawn(effect);
    let scatter = matches!(s.target, Target::Block(..));
    let key = match &s.target {
        Target::Grass(_) => Some(grass),
        Target::Block(_, k) => *k,
        Target::View => return "採集できません",
    };
    // Reserve the drop before changing the terrain. Roll it back on rejection.
    let drop = if let Some(k) = key {
        let Ok(id) = f.insert_entity(package) else {
            return "生成できません";
        };
        Some((id, k))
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
        if let Some((id, _)) = drop {
            let _ = f.remove_entity(id);
        }
        return "採集できません";
    }
    if let Some((id, k)) = drop {
        cell.borrow_mut().unwrap().drops.insert(
            id,
            Item {
                archetype_id: k,
                amount: 1,
            },
        );
    }
    // Block effects cover the sprite, including the canopy beyond its footprint.
    let count = if scatter {
        (s.rect.size().element_product() / 4.0).ceil() as usize
    } else {
        1
    };
    let mut rng = rand::rng();
    for _ in 0..count {
        let position = if scatter {
            Vec2::new(
                rng.random_range(s.rect.min.x..s.rect.max.x),
                rng.random_range(s.rect.min.y..s.rect.max.y),
            )
        } else {
            coord
        };
        if let Ok(id) = f.insert_entity(Entity {
            coord: position,
            ..effect
        }) {
            cell.borrow_mut().unwrap().particles.insert(id, 0.333);
        }
    }
    ""
}

pub fn process(f: &mut Dataflow, dt: f32) {
    let cell = f.find_resources::<Content>().unwrap();
    let expired: Vec<_> = cell
        .borrow_mut()
        .unwrap()
        .particles
        .iter_mut()
        .filter_map(|(&id, time)| {
            *time -= dt;
            (*time <= 0.).then_some(id)
        })
        .collect();
    for id in expired {
        let _ = f.remove_entity(id);
    }
    if cell.borrow().unwrap().drops.is_empty() {
        return;
    }
    let (Some(pos), Some(bag)) = (location(f), inventory::player(f)) else {
        return;
    };
    let radius = Vec2::splat(2.0);
    let candidates: Vec<_> = {
        let r = cell.borrow().unwrap();
        f.find_entity_with_hint_rect(Rect2::new(pos - radius, pos + radius))
            .filter(|id| r.drops.contains_key(id))
            .copied()
            .collect()
    };
    for id in candidates {
        let Ok(e) = f.get_entity(id) else { continue };
        if e.coord.distance_squared(pos) > 4.0 {
            continue;
        }
        let next = e.coord.lerp(pos, (dt * 10.).clamp(0., 1.));
        if next.distance_squared(pos) < 0.25 {
            let item = cell.borrow().unwrap().drops[&id].clone();
            if f.insert_item(bag, item.clone()).is_ok() && f.remove_entity(id).is_err() {
                f.remove_item(bag, item).unwrap();
            }
        } else {
            let _ = f.move_entity(id, next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                    Rc::new(Cleanup),
                    Rc::new(Cleanup),
                ],
            },
        });
        f.insert_resources(PlayerResource::new()).unwrap();
        let mut content = Content {
            package: 1,
            effect: 2,
            ..Default::default()
        };
        content.blocks.insert(0, ("tree", Some(0)));
        f.insert_resources(content).unwrap();
        let player = f.insert_entity(Entity::default()).unwrap();
        let coord = core::IVec2::new(-40, 0);
        f.insert_block(Block {
            coord,
            ..Default::default()
        })
        .unwrap();
        let bounds = hint_rect + coord.as_vec2();
        let center = (bounds.min + bounds.max) * 0.5;
        assert_eq!(harvest(&mut f, 2, center), "");
        let cell = f.find_resources::<Content>().unwrap();
        let effects: Vec<_> = cell.borrow().unwrap().particles.keys().copied().collect();
        assert_eq!(effects.len(), count);
        assert_eq!(cell.borrow().unwrap().drops.len(), 1);
        let drop = *cell.borrow().unwrap().drops.keys().next().unwrap();
        process(&mut f, 0.3);
        for &id in &effects {
            let e = f.get_entity(id).unwrap();
            assert_eq!(e.archetype_id, 2);
            assert!(e.coord.cmpge(bounds.min).all() && e.coord.cmplt(bounds.max).all());
        }
        process(&mut f, 0.04);
        assert!(effects.iter().all(|&id| f.get_entity(id).is_err()));
        assert!(cell.borrow().unwrap().particles.is_empty());
        assert_eq!(f.get_entity(drop).unwrap().coord, center);
        f.move_entity(player, center + Vec2::X).unwrap();
        process(&mut f, 0.1);
        assert!(f.get_entity(drop).is_err());
        assert!(cell.borrow().unwrap().drops.is_empty());
        assert_eq!(
            f.get_item_amount(inventory::player(&f).unwrap(), 0)
                .unwrap(),
            1
        );
    }
}
