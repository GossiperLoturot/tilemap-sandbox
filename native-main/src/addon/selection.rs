use super::{BreakableSystem, item_entity::ItemEntityResource};
use ahash::AHashMap;
use godot::prelude::{VarDictionary, Vector2, vdict};
use native_core::{self as core, Rect2, Vec2, dataflow::*};

struct SelectionResource {
    actors: AHashMap<u16, &'static str>,
}

impl Resource for SelectionResource {}

pub(super) enum Target {
    Grass(TileId),
    Block(BlockId, Option<u16>),
    View,
}

pub(super) struct Selection {
    title: String,
    pub(super) rect: Rect2,
    pub(super) target: Target,
}

pub struct SelectionSystem;
impl SelectionSystem {
    pub fn register(b: &mut core::ContextBuilder) {
        b.add_resource(|reg| SelectionResource {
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
        });
    }

    pub(super) fn select(f: &Dataflow, mode: i32, p: Vec2) -> Option<Selection> {
        let c = p.floor().as_ivec2();
        match mode {
            1 => {
                let id = *f.find_tile_with_point(c)?;
                let t = f.get_tile(id).ok()?;
                let grass = BreakableSystem::is_grass(f, t.archetype_id);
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
                let (title, target) = if let Some(info) = BreakableSystem::block(f, b.archetype_id)
                {
                    (info.name, Target::Block(id, info.drop_item))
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
            3 => {
                let actors = f.find_resources::<SelectionResource>().ok()?;
                let actors = actors.borrow().ok()?;
                let drops = f.find_resources::<ItemEntityResource>().ok()?;
                let drops = drops.borrow().ok()?;
                f.find_entity_with_hint_point(p)
                    .filter_map(|id| {
                        let e = f.get_entity(*id).ok()?;
                        let title = if let Some(item) = drops.drops.get(id) {
                            f.get_item_archetype(item.archetype_id)
                                .ok()?
                                .display_name
                                .clone()
                        } else {
                            actors.actors.get(&e.archetype_id)?.to_string()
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
