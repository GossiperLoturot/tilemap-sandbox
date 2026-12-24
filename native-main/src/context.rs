use glam::*;
use godot::prelude::*;

use native_core as core;
use crate::addon;

#[derive(GodotClass)]
#[class(init, tool, base=Object)]
pub struct Context {
    context: Option<core::Context>,
}

#[godot_api]
impl Context {
    #[func]
    fn get_player_location(&self) -> Vector2 {
        self.context.as_ref().and_then(|c| addon::PlayerSystem::location(&c.dataflow))
            .map_or(Vector2::ZERO, |p| Vector2::new(p.x, p.y))
    }

    #[func]
    fn inspect_target(&self, mode: i32, position: Vector2) -> VarDictionary {
        self.context.as_ref().map(|c| addon::SelectionSystem::inspect(&c.dataflow, mode, Vec2::new(position.x, position.y))).unwrap_or_default()
    }

    #[func]
    fn break_target(&mut self, mode: i32, position: Vector2) -> GString {
        let Some(c) = self.context.as_mut() else { return "未初期化".into() };
        addon::BreakableSystem::harvest(&mut c.dataflow, mode, Vec2::new(position.x, position.y)).into()
    }

    #[func]
    fn get_item_catalog(&self) -> VarDictionary {
        self.context.as_ref().map(|c| addon::inventory::catalog(&c.dataflow)).unwrap_or_default()
    }

    #[func]
    fn get_automation_catalog(&self) -> VarDictionary {
        let Some(ctx) = self.context.as_ref() else { return Default::default() };
        addon::client::catalog(&ctx.dataflow)
    }

    #[func]
    fn can_place_block(&self, kind: u16, coord: Vector2i) -> bool {
        let Some(ctx) = self.context.as_ref() else { return Default::default() };
        addon::client::can_place(&ctx.dataflow, kind, IVec2::new(coord.x, coord.y))
    }

    #[func]
    fn place_block(&mut self, kind: u16, coord: Vector2i) -> GString {
        let Some(ctx) = self.context.as_mut() else { return "未初期化".into() };
        addon::client::place(&mut ctx.dataflow, kind, IVec2::new(coord.x, coord.y)).err().unwrap_or_default().into()
    }

    #[func]
    fn inspect_block(&self, coord: Vector2i) -> VarDictionary {
        let Some(ctx) = self.context.as_ref() else { return Default::default() };
        addon::client::inspect(&ctx.dataflow, IVec2::new(coord.x, coord.y))
    }

    #[func]
    fn get_player_inventory(&self) -> VarArray {
        let Some(ctx) = self.context.as_ref() else { return Default::default() };
        addon::inventory::player_items(&ctx.dataflow)
    }

    #[func]
    fn transfer_item(&mut self, coord: Vector2i, slot: u16, item: u16, amount: u32, deposit: bool) -> GString {
        let Some(ctx) = self.context.as_mut() else { return "未初期化".into() };
        addon::client::transfer(&mut ctx.dataflow, IVec2::new(coord.x, coord.y), slot, item, amount, deposit).err().unwrap_or_default().into()
    }

    #[func]
    fn set_block_enabled(&mut self, coord: Vector2i, enabled: bool) -> GString {
        let Some(ctx) = self.context.as_mut() else { return "未初期化".into() };
        addon::client::enable(&mut ctx.dataflow, IVec2::new(coord.x, coord.y), enabled).err().unwrap_or_default().into()
    }

    #[func]
    fn remove_block(&mut self, coord: Vector2i) -> GString {
        let Some(ctx) = self.context.as_mut() else { return "未初期化".into() };
        addon::client::remove(&mut ctx.dataflow, IVec2::new(coord.x, coord.y)).err().unwrap_or_default().into()
    }


    #[func]
    fn open(&mut self, viewport: Gd<godot::classes::Viewport>) {
        let mut builder = core::ContextBuilder::new();

        // dirt tile
        builder.add_tile("tile_dirt".into(), |_| core::TileInfo {
            display_name: "Dirt".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/dirt.webp")],
                ..Default::default()
            }],
            collision: false,
            ..Default::default()
        });

        // grass tile
        builder.add_tile("tile_grass".into(), |_| core::TileInfo {
            display_name: "Grass".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/grass.webp")],
                ..Default::default()
            }],
            collision: false,
            ..Default::default()
        });

        // dandelion block
        builder.add_block("block_dandelion".into(), |_| core::BlockInfo {
            display_name: "Dandelion".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/dandelion.webp")],
                ..Default::default()
            }],
            size: IVec2::new(1, 1),
            rendering_rect: core::Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
            ..Default::default()
        });

        // fallen leaves block
        builder.add_block("block_fallenleaves".into(), |_| core::BlockInfo {
            display_name: "Fallen Leaves".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/fallenleaves.webp")],
                ..Default::default()
            }],
            size: IVec2::new(1, 1),
            rendering_rect: core::Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
            ..Default::default()
        });

        // mix grass block
        builder.add_block("block_mixgrass".into(), |_| core::BlockInfo {
            display_name: "Grass".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/mixgrass.webp")],
                ..Default::default()
            }],
            y_sorting: true,
            size: IVec2::new(1, 1),
            rendering_rect: core::Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
            ..Default::default()
        });

        // mix pebbles block
        builder.add_block("block_mixpebbles".into(), |_| core::BlockInfo {
            display_name: "Pebbles".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![load("res://images/mixpebbles.webp")],
                ..Default::default()
            }],
            size: IVec2::new(1, 1),
            rendering_rect: core::Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
            ..Default::default()
        });

        // oak tree block
        builder.add_block("block_oaktree".into(), |_| core::BlockInfo {
            display_name: "Oak Tree".into(),
            sprites: vec![core::SpriteInfo {
                images: vec![
                    load("res://images/oaktree_0.webp"),
                    load("res://images/oaktree_1.webp"),
                ],
                step_tick: 48,
                is_loop: true,
            }],
            y_sorting: true,
            size: IVec2::new(4, 2),
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.5, 0.0), Vec2::new(0.5, 2.0))),
            rendering_rect: core::Rect2::new(Vec2::new(-2.0, 0.0), Vec2::new(2.0, 6.0)),
            ..Default::default()
        });

        // player entity
        builder.add_entity("entity_player".into(), |_| core::EntityInfo {
            display_name: "Player".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/player_idle0.webp"),
                        load("res://images/player_idle1.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/player_idle0r.webp"),
                        load("res://images/player_idle1r.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/player_idle0.webp"),
                        load("res://images/player_walk0.webp"),
                        load("res://images/player_idle1.webp"),
                        load("res://images/player_walk1.webp"),
                    ],
                    step_tick: 6,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/player_idle0r.webp"),
                        load("res://images/player_walk0r.webp"),
                        load("res://images/player_idle1r.webp"),
                        load("res://images/player_walk1r.webp"),
                    ],
                    step_tick: 6,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-0.75, 0.0), Vec2::new(0.75, 2.25)),
            event_handler: core::EventHandler::new(addon::PlayerEventHandler),
            ..Default::default()
        });

        // pig entity
        builder.add_entity("entity_pig".into(), |_| core::EntityInfo {
            display_name: "Pig".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/pig_idle0.webp"),
                        load("res://images/pig_idle1.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/pig_walk0.webp"),
                        load("res://images/pig_idle0.webp"),
                        load("res://images/pig_walk1.webp"),
                        load("res://images/pig_idle1.webp"),
                    ],
                    step_tick: 12,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 2.0)),
            event_handler: core::EventHandler::new(addon::AnimalEventHandler),
            ..Default::default()
        });

        // cow entity
        builder.add_entity("entity_cow".into(), |_| core::EntityInfo {
            display_name: "Cow".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/cow_idle0.webp"),
                        load("res://images/cow_idle1.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/cow_walk0.webp"),
                        load("res://images/cow_idle0.webp"),
                        load("res://images/cow_walk1.webp"),
                        load("res://images/cow_idle1.webp"),
                    ],
                    step_tick: 12,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 2.0)),
            event_handler: core::EventHandler::new(addon::AnimalEventHandler),
            ..Default::default()
        });

        // sheep entity
        builder.add_entity("entity_sheep".into(), |_| core::EntityInfo {
            display_name: "Sheep".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/sheep_idle0.webp"),
                        load("res://images/sheep_idle1.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/sheep_walk0.webp"),
                        load("res://images/sheep_idle0.webp"),
                        load("res://images/sheep_walk1.webp"),
                        load("res://images/sheep_idle1.webp"),
                    ],
                    step_tick: 12,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 2.0)),
            event_handler: core::EventHandler::new(addon::AnimalEventHandler),
            ..Default::default()
        });

        // chicken entity
        builder.add_entity("entity_chicken".into(), |_| core::EntityInfo {
            display_name: "Chicken".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/chicken_idle.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/chicken_walk.webp"),
                        load("res://images/chicken_idle.webp"),
                    ],
                    step_tick: 12,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-0.5, 0.0), Vec2::new(0.5, 1.0)),
            event_handler: core::EventHandler::new(addon::AnimalEventHandler),
            ..Default::default()
        });

        // bird entity
        builder.add_entity("entity_bird".into(), |_| core::EntityInfo {
            display_name: "Bird".into(),
            sprites: vec![
                core::SpriteInfo {
                    images: vec![
                        load("res://images/bird_idle.webp"),
                    ],
                    step_tick: 24,
                    is_loop: true,
                },
                core::SpriteInfo {
                    images: vec![
                        load("res://images/bird_walk.webp"),
                        load("res://images/bird_idle.webp"),
                    ],
                    step_tick: 12,
                    is_loop: true,
                },
            ],
            y_sorting: true,
            collision_rect: Some(core::Rect2::new(Vec2::new(-0.4, 0.1), Vec2::new(0.4, 0.9))),
            rendering_rect: core::Rect2::new(Vec2::new(-0.5, 0.0), Vec2::new(0.5, 1.0)),
            event_handler: core::EventHandler::new(addon::AnimalEventHandler),
            ..Default::default()
        });

        // generator resource
        builder.add_resource(|registry| addon::GeneratorResource::new(
            vec![
                Box::new(addon::DiscreteGenerator {
                    probability: 0.75,
                    sample_fn: {
                        let archetype_id = registry.get("tile_grass");
                        move |dataflow, coord| {
                            let tile = core::dataflow::Tile { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_tile(tile);
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 1.0,
                    sample_fn: {
                        let archetype_id = registry.get("tile_dirt");
                        move |dataflow, coord| {
                            let tile = core::dataflow::Tile { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_tile(tile);
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 0.01,
                    sample_fn: {
                        let archetype_id = registry.get("block_oaktree");
                        move |dataflow, coord| {
                            let block = core::dataflow::Block { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_block(block);
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 0.1,
                    sample_fn: {
                        let archetype_id = registry.get("block_dandelion");
                        move |dataflow, coord| {
                            let block = core::dataflow::Block { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_block(block);
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 0.1,
                    sample_fn: {
                        let archetype_id = registry.get("block_mixgrass");
                        move |dataflow, coord| {
                            let block = core::dataflow::Block { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_block(block);
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 0.04,
                    sample_fn: {
                        let archetype_id = registry.get("block_fallenleaves");
                        move |dataflow, coord| {
                            let _ = dataflow.insert_block(core::dataflow::Block { archetype_id, coord, ..Default::default() });
                        }
                    }
                }),
                Box::new(addon::DiscreteGenerator {
                    probability: 0.04,
                    sample_fn: {
                        let archetype_id = registry.get("block_mixpebbles");
                        move |dataflow, coord| {
                            let _ = dataflow.insert_block(core::dataflow::Block { archetype_id, coord, ..Default::default() });
                        }
                    }
                }),
                Box::new(addon::RandomGenerator {
                    probability: 0.01,
                    sample_fn: {
                        let archetype_id = registry.get("entity_bird");
                        move |dataflow, coord| {
                            let entity = core::dataflow::Entity { archetype_id, coord, ..Default::default() };
                            let _ = dataflow.insert_entity(entity);
                        }
                    }
                }),
            ]
        ));

        // player resource
        builder.add_resource(|_| addon::PlayerResource::new());
        addon::inventory::register(&mut builder);
        addon::AutomationSystem::register(&mut builder);
        addon::SelectionSystem::register(&mut builder);
        addon::BreakableSystem::register(&mut builder);
        addon::ItemEntitySystem::register(&mut builder);
        addon::ParticleSystem::register(&mut builder);

        // player spawn resource
        builder.add_resource(|registry| addon::PlayerSpawnResource { archetype_id: registry.get("entity_player") });

        // animal resource
        builder.add_resource(|_| addon::AnimalResource::new());

        let field = load::<godot::classes::Shader>("res://shaders/field.gdshader");
        let shadow = load::<godot::classes::Shader>("res://shaders/field_shadow.gdshader");
        let desc = core::BuildInfo {
            tile_shaders: vec![field.clone()],
            block_shaders: vec![field.clone(), shadow.clone()],
            entity_shaders: vec![field, shadow],
            viewport,
        };
        self.context = Some(builder.build(desc));
    }

    #[func]
    fn close(&mut self) {
        self.context = None;
    }

    #[func]
    fn spawn_player(&mut self) {
        let context = self.context.as_mut().unwrap();

        addon::PlayerSpawnSystem::spawn(&mut context.dataflow).unwrap();
    }

    // update system

    #[func]
    fn process(&mut self, delta_secs: f64) {
        let context = self.context.as_mut().unwrap();

        let delta_secs = delta_secs as f32;
        let before = context.dataflow.get_tick();
        context.dataflow.process(delta_secs);
        let ticks = context.dataflow.get_tick().wrapping_sub(before);
        addon::AutomationSystem::process(&mut context.dataflow, ticks).unwrap();

        // player system
        addon::PlayerSystem::process(&mut context.dataflow, delta_secs).unwrap();
        addon::ParticleSystem::process(&mut context.dataflow, delta_secs);
        addon::ItemEntitySystem::process(&mut context.dataflow, delta_secs);
        // animal system
        addon::AnimalSystem::process(&mut context.dataflow, delta_secs).unwrap();
    }

    #[func]
    fn generate_field(&mut self, rect: Rect2) {
        let context = self.context.as_mut().unwrap();

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        addon::GeneratorSystem::generate(&mut context.dataflow, rect).unwrap();
    }

    #[func]
    fn queue_input(&mut self, input: Vector2) {
        let context = self.context.as_mut().unwrap();

        let input = Vec2::new(input.x, input.y);
        addon::PlayerSystem::queue_input(&mut context.dataflow, input).unwrap();
    }

    // draw

    #[func]
    fn draw_field(&mut self, rect: Rect2) {
        let context = self.context.as_mut().unwrap();

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        context.tile_field_view.update_view(&context.dataflow, rect);
        context.block_field_view.update_view(&context.dataflow, rect);
        context.entity_field_view.update_view(&context.dataflow, rect);
    }
}
