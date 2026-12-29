use glam::*;
use godot::prelude::*;
use native_core as core;

use crate::addon::{
    CommandError, animal, automation, content, crafting, equipment, generator, inventory,
    item_entity, logistics, particle, player, selection,
};
use crate::types;

// Keep the owner alive while a wrapper borrows the current session.
macro_rules! session {
    ($api:expr,$game:ident,$fallback:expr) => {
        let Some(owner) = $api.state.upgrade() else {
            return $fallback;
        };
        let mut state = owner.borrow_mut();
        let Some($game) = state.as_mut() else {
            return $fallback;
        };
    };
}

type Shared = std::cell::RefCell<Option<Game>>;

struct Game {
    context: core::Context,
    items: std::collections::BTreeMap<i64, Gd<types::ItemInfo>>,
    blocks: std::collections::BTreeMap<i64, Gd<types::BlockInfo>>,
    recipes: std::collections::BTreeMap<i64, Gd<types::RecipeInfo>>,
    version: i64,
}

impl Game {
    fn new(context: core::Context) -> Self {
        let f = &context.dataflow;
        let items = inventory::catalog(f)
            .into_iter()
            .map(|item| {
                let id = i64::from(item.id);
                (
                    id,
                    types::ItemInfo::make(
                        id,
                        item.title.as_str().into(),
                        item.image.as_str().into(),
                        item.description.as_str().into(),
                    ),
                )
            })
            .collect();
        let blocks = equipment::catalog(f)
            .into_iter()
            .map(|b| {
                let id = i64::from(b.id);
                (
                    id,
                    types::BlockInfo::make(
                        id,
                        b.item_id.into(),
                        b.title.as_str().into(),
                        Vector2i::new(b.size.x, b.size.y),
                        b.role.as_str().into(),
                        b.belt,
                        b.input,
                        b.output,
                    ),
                )
            })
            .collect();
        let recipes = crafting::recipes(f)
            .into_iter()
            .map(|(i, p)| {
                let id = i as i64;
                (
                    id,
                    types::RecipeInfo::make(
                        id,
                        types::stacks(&p.take),
                        types::stacks(&p.give),
                        p.ticks as i64,
                        p.machine.map_or(-1, i64::from),
                        p.score as i64,
                    ),
                )
            })
            .collect();
        Self {
            version: inventory::version(f),
            items,
            blocks,
            recipes,
            context,
        }
    }
}

fn cellv(p: Vector2i) -> IVec2 {
    IVec2::new(p.x, p.y)
}

fn vec(p: Vector2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

fn selection_mode(mode: i64) -> Option<selection::SelectionMode> {
    match mode {
        types::SelectionMode::TILE => Some(selection::SelectionMode::Tile),
        types::SelectionMode::BLOCK => Some(selection::SelectionMode::Block),
        types::SelectionMode::ENTITY => Some(selection::SelectionMode::Entity),
        _ => None,
    }
}

fn selection(f: &core::dataflow::Dataflow, m: i64, p: Vector2) -> Option<Gd<types::SelectionInfo>> {
    let s = selection::SelectionSystem::select(f, selection_mode(m)?, vec(p))?;
    let min = Vector2::new(s.rect.min.x, s.rect.min.y);
    let max = Vector2::new(s.rect.max.x, s.rect.max.y);
    Some(types::SelectionInfo::make(
        s.title.as_str().into(),
        Rect2::new(min, max - min),
        s.is_harvestable(),
    ))
}

fn equipment(f: &core::dataflow::Dataflow, p: Vector2i) -> Option<Gd<types::EquipmentInfo>> {
    let info = equipment::inspect(f, cellv(p))?;
    let mut slots = VarDictionary::new();
    for (slot, items) in info.slots {
        slots.set(slot, &types::stacks(&items));
    }
    Some(types::EquipmentInfo::make(
        info.kind.into(),
        p,
        info.enabled,
        info.status.into(),
        info.elapsed.into(),
        info.ticks.into(),
        slots,
    ))
}

fn line(l: logistics::LineInfo) -> Gd<types::LineInfo> {
    let path: PackedVector2Array = l
        .path
        .into_iter()
        .map(|p| Vector2::new(p.x, p.y))
        .collect();
    types::LineInfo::make(l.id, path, l.progress, l.blocked)
}

fn craft_error(error: crafting::Failure) -> (i64, &'static str) {
    match error {
        crafting::Failure::Invalid => (types::ErrorCode::INVALID_ARGUMENT, "Invalid recipe"),
        crafting::Failure::Machine => (
            types::ErrorCode::MACHINE_UNAVAILABLE,
            "No required machine is available",
        ),
        crafting::Failure::Missing => (
            types::ErrorCode::INSUFFICIENT_ITEMS,
            "Insufficient materials",
        ),
        crafting::Failure::Score => (
            types::ErrorCode::CRAFT_SCORE_EXCEEDED,
            "Crafting score limit exceeded",
        ),
        crafting::Failure::Auto => (types::ErrorCode::AUTO_SUPPLIED, "Supplied automatically"),
        crafting::Failure::Cycle => (
            types::ErrorCode::CYCLIC_RECIPE,
            "Recipe cycle or too many steps",
        ),
        crafting::Failure::Full => (types::ErrorCode::INVENTORY_FULL, "Shared inventory is full"),
        crafting::Failure::Overflow => (
            types::ErrorCode::INVALID_ARGUMENT,
            "Output quantity limit exceeded",
        ),
    }
}

fn fail(code: i64, msg: &str) -> Gd<types::ActionResult> {
    types::ActionResult::make(false, code, msg.into())
}

fn invalid() -> Gd<types::ActionResult> {
    fail(types::ErrorCode::INVALID_ARGUMENT, "Invalid arguments")
}

fn closed() -> Gd<types::ActionResult> {
    fail(types::ErrorCode::NOT_INITIALIZED, "Not initialized")
}

fn ok() -> Gd<types::ActionResult> {
    types::ActionResult::make(true, 0, GString::new())
}

fn reason(e: CommandError, default: i64) -> (i64, &'static str) {
    match e {
        CommandError::MissingItems(m) => (types::ErrorCode::INSUFFICIENT_ITEMS, m),
        CommandError::NotFound(m) => (types::ErrorCode::NOT_FOUND, m),
        CommandError::Rejected(m) => (default, m),
    }
}

fn action(r: Result<(), CommandError>, code: i64) -> Gd<types::ActionResult> {
    match r {
        Ok(()) => ok(),
        Err(e) => {
            let (code, message) = reason(e, code);
            fail(code, message)
        }
    }
}

fn transfer_error(e: inventory::TransferError) -> Gd<types::TransferResult> {
    let error = match e {
        inventory::TransferError::Empty => {
            fail(types::ErrorCode::INSUFFICIENT_ITEMS, "Not enough items")
        }
        inventory::TransferError::Full => fail(
            types::ErrorCode::INVENTORY_FULL,
            "Destination inventory is full",
        ),
        inventory::TransferError::Rejected(message) => {
            fail(types::ErrorCode::INVALID_OPERATION, message)
        }
    };
    transfer(error, 0)
}

fn transfer(e: Gd<types::ActionResult>, n: u32) -> Gd<types::TransferResult> {
    let e = e.bind();
    types::TransferResult::make(e.success, e.error_code, e.message.clone(), n.into())
}

fn route(path: Array<Vector2i>) -> Vec<IVec2> {
    path.iter_shared().map(cellv).collect()
}

#[derive(GodotClass)]
#[class(tool, base=Object)]
pub struct Context {
    state: std::rc::Rc<Shared>,
    base: Base<Object>,
    #[var(no_set)]
    world: Gd<WorldAPI>,
    #[var(no_set)]
    player: Gd<PlayerAPI>,
    #[var(no_set)]
    catalog: Gd<CatalogAPI>,
    #[var(no_set)]
    inventory: Gd<InventoryAPI>,
    #[var(no_set)]
    selection: Gd<SelectionAPI>,
    #[var(no_set)]
    equipment: Gd<EquipmentAPI>,
    #[var(no_set)]
    logistics: Gd<LogisticsAPI>,
    #[var(no_set)]
    crafting: Gd<CraftingAPI>,
    #[var(no_set)]
    renderer: Gd<RendererAPI>,
}

#[godot_api]
impl IObject for Context {
    fn init(base: Base<Object>) -> Self {
        let state = std::rc::Rc::new(std::cell::RefCell::new(None));
        Self {
            base,
            world: Gd::from_init_fn(|base| WorldAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            player: Gd::from_init_fn(|base| PlayerAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            catalog: Gd::from_init_fn(|base| CatalogAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            inventory: Gd::from_init_fn(|base| InventoryAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            selection: Gd::from_init_fn(|base| SelectionAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            equipment: Gd::from_init_fn(|base| EquipmentAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            logistics: Gd::from_init_fn(|base| LogisticsAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            crafting: Gd::from_init_fn(|base| CraftingAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            renderer: Gd::from_init_fn(|base| RendererAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            state,
        }
    }
}

fn notify<T: GodotClass + Inherits<Object>>(obj: &Gd<T>, name: &str, args: &[Variant]) {
    obj.clone().upcast::<Object>().emit_signal(name, args);
}

#[godot_api]
impl Context {
    #[signal]
    fn opened();

    #[signal]
    fn closed();

    #[func]
    fn is_open(&self) -> bool {
        self.state.borrow().is_some()
    }

    #[func]
    fn get_tick(&self) -> i64 {
        self.state
            .borrow()
            .as_ref()
            .map_or(0, |g| g.context.dataflow.get_tick() as i64)
    }

    #[func]
    fn close(&self) {
        if self.state.take().is_some() {
            notify(&self.to_gd(), "closed", &[])
        }
    }

    #[func]
    fn open(&self, viewport: Gd<godot::classes::Viewport>) -> Gd<types::ActionResult> {
        self.close();

        let builder = match content::load_builder() {
            Ok(builder) => builder,
            Err(error) => {
                godot_error!("{error}");
                return fail(types::ErrorCode::CONTENT_ERROR, &error);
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

        let mut context = builder.build(desc);
        if let Err(e) = inventory::initialize(&mut context.dataflow) {
            return fail(types::ErrorCode::CONTENT_ERROR, &format!("{e:?}"));
        }
        self.state.replace(Some(Game::new(context)));
        notify(&self.to_gd(), "opened", &[]);
        ok()
    }

    #[func]
    fn process(&self, delta_secs: f64) {
        if !delta_secs.is_finite() || delta_secs < 0.0 {
            return;
        }
        let mut state = self.state.borrow_mut();
        let Some(g) = state.as_mut() else { return };
        let context = &mut g.context;

        let delta_secs = delta_secs as f32;
        let before = context.dataflow.get_tick();
        context.dataflow.process(delta_secs);
        let ticks = context.dataflow.get_tick().wrapping_sub(before);
        if let Err(e) = automation::AutomationSystem::process(&mut context.dataflow, ticks) {
            godot_error!("{e:?}");
            return;
        }

        // player system
        if player::PlayerSystem::current(&context.dataflow).is_some()
            && let Err(e) = player::PlayerSystem::process(&mut context.dataflow, delta_secs)
        {
            godot_error!("{e:?}");
            return;
        }
        particle::ParticleSystem::process(&mut context.dataflow, delta_secs);
        item_entity::ItemEntitySystem::process(&mut context.dataflow, delta_secs);
        // animal system
        if let Err(e) = animal::AnimalSystem::process(&mut context.dataflow, delta_secs) {
            godot_error!("{e:?}");
            return;
        }

        let collected = inventory::drain_events(&context.dataflow);
        let v = inventory::version(&context.dataflow);
        let old = std::mem::replace(&mut g.version, v);
        drop(state);
        if old != v {
            notify(&self.inventory, "global_changed", &[v.to_variant()]);
        }
        for x in collected {
            notify(
                &self.inventory,
                "item_collected",
                &[x.archetype_id.to_variant(), x.amount.to_variant()],
            )
        }
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct WorldAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl WorldAPI {
    #[func]
    fn generate(&self, world_rect: Rect2) {
        let rect = world_rect;
        session!(self, game, Default::default());
        let context = &mut game.context;

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        if let Err(e) = generator::GeneratorSystem::generate(&mut context.dataflow, rect) {
            godot_error!("{e:?}")
        }
    }

    #[func]
    fn world_to_cell(&self, world_position: Vector2) -> Vector2i {
        world_position.floor().to_vector2i()
    }

    #[func]
    fn cell_to_world(&self, cell: Vector2i) -> Vector2 {
        cell.to_vector2()
    }

    #[func]
    fn get_cell_center(&self, cell: Vector2i) -> Vector2 {
        cell.to_vector2() + Vector2::splat(0.5)
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct PlayerAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl PlayerAPI {
    #[func]
    fn spawn(&self) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        if player::PlayerSystem::location(f).is_some() {
            return fail(types::ErrorCode::ALREADY_EXISTS, "Player already spawned");
        }
        match player::PlayerSpawnSystem::spawn(f) {
            Ok(_) => ok(),
            Err(e) => fail(types::ErrorCode::INTERNAL_ERROR, &format!("{e:?}")),
        }
    }

    #[func]
    fn exists(&self) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        player::PlayerSystem::location(f).is_some()
    }

    #[func]
    fn get_position(&self) -> Vector2 {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        player::PlayerSystem::location(f).map_or(Vector2::ZERO, |p| Vector2::new(p.x, p.y))
    }

    #[func]
    fn queue_movement(&self, direction: Vector2) {
        session!(self, game, Default::default());
        let context = &mut game.context;
        if !direction.is_finite() {
            return;
        }
        let input = direction;

        let input = Vec2::new(input.x, input.y);
        if let Err(e) = player::PlayerSystem::queue_input(&mut context.dataflow, input) {
            godot_error!("{e:?}")
        }
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct CatalogAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl CatalogAPI {
    #[func]
    fn get_item(&self, item_id: i64) -> Option<Gd<types::ItemInfo>> {
        session!(self, game, Default::default());
        game.items.get(&item_id).cloned()
    }

    #[func]
    fn get_items(&self) -> Array<Gd<types::ItemInfo>> {
        session!(self, game, Default::default());
        game.items.values().cloned().collect()
    }

    #[func]
    fn get_block(&self, block_type_id: i64) -> Option<Gd<types::BlockInfo>> {
        session!(self, game, Default::default());
        game.blocks.get(&block_type_id).cloned()
    }

    #[func]
    fn get_blocks(&self) -> Array<Gd<types::BlockInfo>> {
        session!(self, game, Default::default());
        game.blocks.values().cloned().collect()
    }

    #[func]
    fn get_recipe(&self, recipe_id: i64) -> Option<Gd<types::RecipeInfo>> {
        session!(self, game, Default::default());
        game.recipes.get(&recipe_id).cloned()
    }

    #[func]
    fn get_recipes(&self) -> Array<Gd<types::RecipeInfo>> {
        session!(self, game, Default::default());
        game.recipes.values().cloned().collect()
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct InventoryAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl InventoryAPI {
    fn transfer_equipment(
        &self,
        cell: Vector2i,
        slot_id: i64,
        item_id: i64,
        amount: i64,
        direction: inventory::Direction,
    ) -> Gd<types::TransferResult> {
        session!(self, game, transfer(closed(), 0));
        let f = &mut game.context.dataflow;
        if !game.items.contains_key(&item_id)
            || !(1..=u32::MAX as i64).contains(&amount)
            || !(0..types::InventorySlot::COUNT).contains(&slot_id)
        {
            return transfer(invalid(), 0);
        }
        match equipment::transfer(
            f,
            cellv(cell),
            slot_id as u16,
            item_id as u16,
            amount as u32,
            direction,
        ) {
            Ok(n) => transfer(ok(), n),
            Err(e) => transfer_error(e),
        }
    }
    #[func]
    fn get_global_stack_limit(&self) -> i64 {
        session!(self, game, 0);
        let f = &game.context.dataflow;
        inventory::stack_limit(f).into()
    }
    #[signal]
    fn global_changed(version: i64);

    #[signal]
    fn item_collected(item_id: i64, amount: i64);

    #[func]
    fn get_global_items(&self) -> Array<Gd<types::ItemStack>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        types::stacks(inventory::global_items(f))
    }

    #[func]
    fn get_global_version(&self) -> i64 {
        session!(self, game, -1);
        let f = &mut game.context.dataflow;
        inventory::version(f)
    }

    #[func]
    fn get_global_amount(&self, item_id: i64) -> i64 {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        item_id
            .try_into()
            .map_or(0, |id| inventory::amount(f, id).into())
    }

    #[func]
    fn deposit_to_equipment(
        &self,
        cell: Vector2i,
        slot_id: i64,
        item_id: i64,
        amount: i64,
    ) -> Gd<types::TransferResult> {
        self.transfer_equipment(
            cell,
            slot_id,
            item_id,
            amount,
            inventory::Direction::Deposit,
        )
    }

    #[func]
    fn withdraw_from_equipment(
        &self,
        cell: Vector2i,
        slot_id: i64,
        item_id: i64,
        amount: i64,
    ) -> Gd<types::TransferResult> {
        self.transfer_equipment(
            cell,
            slot_id,
            item_id,
            amount,
            inventory::Direction::Withdraw,
        )
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct SelectionAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl SelectionAPI {
    #[func]
    fn inspect(&self, mode: i64, world_position: Vector2) -> Option<Gd<types::SelectionInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        selection(f, mode, world_position)
    }

    #[func]
    fn can_harvest(&self, mode: i64, world_position: Vector2) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        selection_mode(mode)
            .and_then(|m| selection::SelectionSystem::select(f, m, vec(world_position)))
            .is_some_and(|s| s.is_harvestable())
    }

    #[func]
    fn harvest(&self, mode: i64, world_position: Vector2) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        let Some(mode) = selection_mode(mode) else {
            return invalid();
        };
        action(
            selection::SelectionSystem::harvest(f, mode, vec(world_position)),
            types::ErrorCode::INVALID_OPERATION,
        )
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct EquipmentAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl EquipmentAPI {
    #[func]
    fn get_all(&self) -> Array<Gd<types::EquipmentState>> {
        session!(self, game, Default::default());
        let f = &game.context.dataflow;
        equipment::equipment_states(f)
            .into_iter()
            .map(|(p, kind, status)| {
                types::EquipmentState::make(Vector2i::new(p.x, p.y), kind.into(), status.into())
            })
            .collect()
    }
    #[func]
    fn exists_at(&self, cell: Vector2i) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        equipment::find_equipment(f, cellv(cell)).is_ok()
    }

    #[func]
    fn get_info(&self, cell: Vector2i) -> Option<Gd<types::EquipmentInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        equipment(f, cell)
    }

    #[func]
    fn can_place(&self, block_type_id: i64, cell: Vector2i) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        game.blocks.contains_key(&block_type_id)
            && equipment::can_place(f, block_type_id as u16, cellv(cell))
    }

    #[func]
    fn place(&self, block_type_id: i64, cell: Vector2i) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        if !game.blocks.contains_key(&block_type_id) {
            return invalid();
        }
        action(
            equipment::place(f, block_type_id as u16, cellv(cell)),
            types::ErrorCode::PLACEMENT_BLOCKED,
        )
    }

    #[func]
    fn remove(&self, cell: Vector2i) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(
            equipment::remove(f, cellv(cell)),
            types::ErrorCode::INVALID_OPERATION,
        )
    }

    #[func]
    fn set_enabled(&self, cell: Vector2i, enabled: bool) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(
            equipment::enable(f, cellv(cell), enabled),
            types::ErrorCode::INVALID_OPERATION,
        )
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct LogisticsAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl LogisticsAPI {
    #[func]
    fn can_connect(&self, path: Array<Vector2i>) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        logistics::can_connect(f, &route(path))
    }

    #[func]
    fn connect_line(&self, path: Array<Vector2i>) -> Gd<types::LineResult> {
        session!(
            self,
            game,
            types::LineResult::make(
                false,
                types::ErrorCode::NOT_INITIALIZED,
                "Not initialized".into(),
                -1
            )
        );
        let f = &mut game.context.dataflow;
        match logistics::link(f, route(path)) {
            Ok(id) => types::LineResult::make(true, 0, GString::new(), id),
            Err(e) => {
                let (code, message) = reason(e, types::ErrorCode::INVALID_CONNECTION);
                types::LineResult::make(false, code, message.into(), -1)
            }
        }
    }

    #[func]
    fn remove_line(&self, line_id: i64) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(logistics::unlink(f, line_id), types::ErrorCode::NOT_FOUND)
    }

    #[func]
    fn get_line(&self, line_id: i64) -> Option<Gd<types::LineInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        logistics::lines(f, Some(line_id)).into_iter().next().map(line)
    }

    #[func]
    fn get_lines(&self) -> Array<Gd<types::LineInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        logistics::lines(f, None).into_iter().map(line).collect()
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct CraftingAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl CraftingAPI {
    #[func]
    fn can_craft(&self, recipe_id: i64) -> bool {
        session!(self, game, false);
        game.recipes.contains_key(&recipe_id)
            && crafting::plan(&game.context.dataflow, recipe_id as usize)
                .error
                .is_none()
    }
    #[func]
    fn craft(&self, recipe_id: i64) -> Gd<types::ActionResult> {
        session!(self, game, closed());
        if !game.recipes.contains_key(&recipe_id) {
            return invalid();
        }
        match crafting::craft(&mut game.context.dataflow, recipe_id as usize) {
            Ok(()) => ok(),
            Err(e) => {
                let (code, msg) = craft_error(e);
                fail(code, msg)
            }
        }
    }
    #[func]
    fn get_preview(&self, recipe_id: i64) -> Option<Gd<types::CraftPreview>> {
        session!(self, game, None);
        game.recipes.get(&recipe_id)?;
        let p = crafting::plan(&game.context.dataflow, recipe_id as usize);
        let (code, msg) = p.error.map_or((types::ErrorCode::OK, ""), craft_error);
        Some(types::CraftPreview::make(
            recipe_id,
            p.error.is_none(),
            code,
            msg.into(),
            p.score as i64,
            p.limit.into(),
            types::stacks(&p.consumed),
            p.machines.into_iter().map(i32::from).collect(),
            types::stacks(&p.produced),
        ))
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct RendererAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}

#[godot_api]
impl RendererAPI {
    #[func]
    fn draw(&self, world_rect: Rect2) {
        let rect = world_rect;
        session!(self, game, Default::default());
        let context = &mut game.context;

        let position = Vec2::new(rect.position.x, rect.position.y);
        let size = Vec2::new(rect.size.x, rect.size.y);
        let rect = core::Rect2::new(position, position + size);
        context.tile_field_view.update_view(&context.dataflow, rect);
        context
            .block_field_view
            .update_view(&context.dataflow, rect);
        context
            .entity_field_view
            .update_view(&context.dataflow, rect);
    }
}
