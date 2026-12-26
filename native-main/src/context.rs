use glam::*;
use godot::prelude::*;

use crate::addon;
use native_core as core;

#[derive(GodotClass)]
// The extension registers a live Context singleton in the editor as well.
#[class(init, tool, base=Object)]
pub struct Context {
    context: Option<core::Context>,
}

#[godot_api]
impl Context {
    #[func]
    fn get_player_location(&self) -> Vector2 {
        self.context
            .as_ref()
            .and_then(|c| addon::PlayerSystem::location(&c.dataflow))
            .map_or(Vector2::ZERO, |p| Vector2::new(p.x, p.y))
    }

    #[func]
    fn inspect_target(&self, mode: i32, position: Vector2) -> VarDictionary {
        self.context
            .as_ref()
            .map(|c| addon::SelectionSystem::inspect(&c.dataflow, mode, Vec2::new(position.x, position.y)))
            .unwrap_or_default()
    }

    #[func]
    fn break_target(&mut self, mode: i32, position: Vector2) -> GString {
        let Some(c) = self.context.as_mut() else {
            return "未初期化".into();
        };
        addon::BreakableSystem::harvest(&mut c.dataflow, mode, Vec2::new(position.x, position.y)).into()
    }

    #[func]
    fn get_item_catalog(&self) -> VarDictionary {
        self.context
            .as_ref()
            .map(|c| addon::inventory::catalog(&c.dataflow))
            .unwrap_or_default()
    }

    #[func]
    fn get_automation_catalog(&self) -> VarDictionary {
        let Some(ctx) = self.context.as_ref() else {
            return Default::default();
        };
        addon::automation::catalog(&ctx.dataflow)
    }

    #[func]
    fn can_place_block(&self, kind: u16, coord: Vector2i) -> bool {
        let Some(ctx) = self.context.as_ref() else {
            return Default::default();
        };
        addon::automation::can_place(&ctx.dataflow, kind, IVec2::new(coord.x, coord.y))
    }

    #[func]
    fn industry(&self, full: bool) -> VarDictionary {
        self.context
            .as_ref()
            .map(|c| addon::automation::snapshot(&c.dataflow, full))
            .unwrap_or_default()
    }

    #[func]
    fn get_base_inventory(&self) -> VarArray {
        let Some(c) = &self.context else {
            return Default::default();
        };
        c.dataflow
            .base()
            .map(|id| addon::inventory::items(&c.dataflow, id))
            .unwrap_or_default()
    }

    #[func]
    fn connect_line(&mut self, path: PackedVector2Array) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::link(
            &mut c.dataflow,
            path.as_slice()
                .iter()
                .map(|v| IVec2::new(v.x as i32, v.y as i32))
                .collect(),
        )
        .err()
        .unwrap_or_default()
        .into()
    }

    #[func]
    fn place_block(&mut self, kind: u16, coord: Vector2i) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::place(&mut c.dataflow, kind, IVec2::new(coord.x, coord.y))
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn remove_line(&mut self, id: i64) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::unlink(&mut c.dataflow, id)
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn supply(&mut self, key: u16, n: u32, send: bool) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::supplies(&mut c.dataflow, key, n, send)
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn manufacture(&mut self, recipe: i32) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::order(&mut c.dataflow, recipe)
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn setup(&mut self, coord: Vector2i, key: u16, n: u32) -> GString {
        let Some(c) = &mut self.context else {
            return "未初期化".into();
        };
        addon::automation::configure(&mut c.dataflow, IVec2::new(coord.x, coord.y), key, n)
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn inspect_block(&self, coord: Vector2i) -> VarDictionary {
        let Some(ctx) = self.context.as_ref() else {
            return Default::default();
        };
        addon::automation::inspect(&ctx.dataflow, IVec2::new(coord.x, coord.y))
    }

    #[func]
    fn has_equipment(&self, coord: Vector2i) -> bool {
        self.context
            .as_ref()
            .is_some_and(|ctx| addon::automation::find_equipment(&ctx.dataflow, IVec2::new(coord.x, coord.y)).is_ok())
    }

    #[func]
    fn get_base_inventory_version(&self) -> i64 {
        let Some(ctx) = &self.context else { return -1 };
        let flow = &ctx.dataflow;
        flow.base()
            .and_then(|id| flow.get_item_page(id).ok())
            .map_or(-1, |page| page.version as i64)
    }

    #[func]
    fn get_player_inventory(&self) -> VarArray {
        let Some(ctx) = self.context.as_ref() else {
            return Default::default();
        };
        addon::inventory::player_items(&ctx.dataflow)
    }

    #[func]
    fn transfer_item(&mut self, coord: Vector2i, slot: u16, item: u16, amount: u32, deposit: bool) -> GString {
        let Some(ctx) = self.context.as_mut() else {
            return "未初期化".into();
        };
        addon::automation::transfer(
            &mut ctx.dataflow,
            IVec2::new(coord.x, coord.y),
            slot,
            item,
            amount,
            deposit,
        )
        .err()
        .unwrap_or_default()
        .into()
    }

    #[func]
    fn set_block_enabled(&mut self, coord: Vector2i, enabled: bool) -> GString {
        let Some(ctx) = self.context.as_mut() else {
            return "未初期化".into();
        };
        addon::automation::enable(&mut ctx.dataflow, IVec2::new(coord.x, coord.y), enabled)
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn remove_block(&mut self, coord: Vector2i) -> GString {
        let Some(ctx) = self.context.as_mut() else {
            return "未初期化".into();
        };
        addon::automation::remove(&mut ctx.dataflow, IVec2::new(coord.x, coord.y))
            .err()
            .unwrap_or_default()
            .into()
    }

    #[func]
    fn open(&mut self, viewport: Gd<godot::classes::Viewport>) -> GString {
        self.context = None;
        let builder = match addon::content::load_builder() {
            Ok(builder) => builder,
            Err(error) => {
                godot_error!("{error}");
                return error.as_str().into();
            }
        };

        let field = load::<godot::classes::Shader>("res://shaders/field.gdshader");
        let shadow = load::<godot::classes::Shader>("res://shaders/field_shadow.gdshader");
        let desc = core::BuildInfo {
            tile_shaders: vec![field.clone()],
            block_shaders: vec![field.clone(), shadow.clone()],
            entity_shaders: vec![field, shadow],
            viewport,
        };
        self.context = Some(builder.build(desc));
        GString::new()
    }

    #[func]
    fn close(&mut self) {
        self.context = None;
    }

    #[func]
    fn spawn_player(&mut self) {
        let Some(context) = self.context.as_mut() else { return };

        addon::PlayerSpawnSystem::spawn(&mut context.dataflow).unwrap();
    }

    // update system

    #[func]
    fn process(&mut self, delta_secs: f64) {
        let Some(context) = self.context.as_mut() else { return };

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
        let Some(context) = self.context.as_mut() else { return };

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        addon::GeneratorSystem::generate(&mut context.dataflow, rect).unwrap();
    }

    #[func]
    fn queue_input(&mut self, input: Vector2) {
        let Some(context) = self.context.as_mut() else { return };

        let input = Vec2::new(input.x, input.y);
        addon::PlayerSystem::queue_input(&mut context.dataflow, input).unwrap();
    }

    // draw

    #[func]
    fn draw_field(&mut self, rect: Rect2) {
        let Some(context) = self.context.as_mut() else { return };

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        context.tile_field_view.update_view(&context.dataflow, rect);
        context.block_field_view.update_view(&context.dataflow, rect);
        context.entity_field_view.update_view(&context.dataflow, rect);
    }
}
