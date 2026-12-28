use crate::{
    addon::{self, PlayerSystem, crafting, equipment, inventory, logistics},
    types::*,
};
use core::dataflow::Dataflow;
use glam::{IVec2, Vec2};
use godot::prelude::*;
use native_core as core;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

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

type Shared = RefCell<Option<Game>>;

struct Game {
    context: core::Context,
    items: BTreeMap<i64, Gd<ItemInfo>>,
    blocks: BTreeMap<i64, Gd<BlockInfo>>,
    recipes: BTreeMap<i64, Gd<RecipeInfo>>,
    version: i64,
}

fn val<T: FromGodot + Default>(d: &VarDictionary, k: &str) -> T {
    d.get(k).and_then(|v| v.try_to().ok()).unwrap_or_default()
}

impl Game {
    fn new(context: core::Context) -> Self {
        let f = &context.dataflow;
        let items = addon::inventory::catalog(f)
            .iter_shared()
            .map(|(i, d)| {
                let i = i.to::<i64>();
                let d = d.to();
                (
                    i,
                    ItemInfo::make(
                        i,
                        val(&d, "title"),
                        val(&d, "image"),
                        val(&d, "description"),
                    ),
                )
            })
            .collect();
        let blocks = equipment::catalog(f)
            .iter_shared()
            .map(|(i, d)| {
                let i = i.to::<i64>();
                let d = d.to();
                (
                    i,
                    BlockInfo::make(
                        i,
                        val(&d, "item_id"),
                        val(&d, "title"),
                        val(&d, "size"),
                        val(&d, "role"),
                        val(&d, "belt"),
                        val(&d, "input"),
                        val(&d, "output"),
                    ),
                )
            })
            .collect();
        let recipes = crafting::recipes(f)
            .into_iter()
            .map(|v| {
                let id = v.bind().recipe_id;
                (id, v)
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
fn selection(f: &Dataflow, m: i64, p: Vector2) -> Option<Gd<SelectionInfo>> {
    let d = addon::SelectionSystem::inspect(f, m.try_into().ok()?, vec(p));
    if d.is_empty() {
        return None;
    }
    let min = val::<Vector2>(&d, "min");
    Some(SelectionInfo::make(
        val(&d, "title"),
        Rect2::new(min, val::<Vector2>(&d, "max") - min),
        val(&d, "harvest"),
    ))
}

fn equipment(f: &Dataflow, p: Vector2i) -> Option<Gd<EquipmentInfo>> {
    let d = equipment::inspect(f, cellv(p));
    if d.is_empty() {
        return None;
    }
    let mut slots = VarDictionary::new();
    for (k, v) in val::<VarDictionary>(&d, "slots").iter_shared() {
        let items: Array<Gd<ItemStack>> = v
            .to::<VarArray>()
            .iter_shared()
            .map(|x| {
                let x = x.to();
                ItemStack::make(val(&x, "kind"), val(&x, "amount"))
            })
            .collect();
        slots.set(&k, &items);
    }
    Some(EquipmentInfo::make(
        val(&d, "kind"),
        p,
        val(&d, "enabled"),
        val(&d, "status"),
        val(&d, "elapsed"),
        val(&d, "ticks"),
        slots,
    ))
}

fn craft_error(error: crafting::Failure) -> (i64, &'static str) {
    use crafting::Failure::*;
    match error {
        Invalid => (ErrorCode::INVALID_ARGUMENT, "Invalid recipe"),
        Machine => (
            ErrorCode::MACHINE_UNAVAILABLE,
            "No required machine is available",
        ),
        Missing => (ErrorCode::INSUFFICIENT_ITEMS, "Insufficient materials"),
        Score => (
            ErrorCode::CRAFT_SCORE_EXCEEDED,
            "Crafting score limit exceeded",
        ),
        Auto => (ErrorCode::AUTO_SUPPLIED, "Supplied automatically"),
        Cycle => (ErrorCode::CYCLIC_RECIPE, "Recipe cycle or too many steps"),
        Full => (ErrorCode::INVENTORY_FULL, "Shared inventory is full"),
        Overflow => (
            ErrorCode::INVALID_ARGUMENT,
            "Output quantity limit exceeded",
        ),
    }
}

fn fail(code: i64, msg: &str) -> Gd<ActionResult> {
    ActionResult::make(false, code, msg.into())
}

fn invalid() -> Gd<ActionResult> {
    fail(ErrorCode::INVALID_ARGUMENT, "Invalid arguments")
}

fn closed() -> Gd<ActionResult> {
    fail(ErrorCode::NOT_INITIALIZED, "Not initialized")
}

fn ok() -> Gd<ActionResult> {
    ActionResult::make(true, 0, GString::new())
}

fn reason(e: addon::CommandError, default: i64) -> (i64, &'static str) {
    use addon::CommandError::*;
    match e {
        MissingItems(m) => (ErrorCode::INSUFFICIENT_ITEMS, m),
        NotFound(m) => (ErrorCode::NOT_FOUND, m),
        Rejected(m) => (default, m),
    }
}

fn action(r: Result<(), addon::CommandError>, code: i64) -> Gd<ActionResult> {
    match r {
        Ok(()) => ok(),
        Err(e) => {
            let (code, message) = reason(e, code);
            fail(code, message)
        }
    }
}

fn transfer_error(e: addon::inventory::TransferError) -> Gd<TransferResult> {
    use addon::inventory::TransferError::*;
    let error = match e {
        Empty => fail(ErrorCode::INSUFFICIENT_ITEMS, "Not enough items"),
        Full => fail(ErrorCode::INVENTORY_FULL, "Destination inventory is full"),
        Rejected(message) => fail(ErrorCode::INVALID_OPERATION, message),
    };
    transfer(error, 0)
}

fn transfer(e: Gd<ActionResult>, n: u32) -> Gd<TransferResult> {
    let e = e.bind();
    TransferResult::make(e.success, e.error_code, e.message.clone(), n.into())
}

fn route(path: Array<Vector2i>) -> Vec<IVec2> {
    path.iter_shared().map(cellv).collect()
}

#[derive(GodotClass)]
#[class(tool, base=Object)]
pub struct Context {
    state: Rc<Shared>,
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
        let state = Rc::new(RefCell::new(None));
        Self {
            base,
            world: Gd::from_init_fn(|base| WorldAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            player: Gd::from_init_fn(|base| PlayerAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            catalog: Gd::from_init_fn(|base| CatalogAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            inventory: Gd::from_init_fn(|base| InventoryAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            selection: Gd::from_init_fn(|base| SelectionAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            equipment: Gd::from_init_fn(|base| EquipmentAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            logistics: Gd::from_init_fn(|base| LogisticsAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            crafting: Gd::from_init_fn(|base| CraftingAPI {
                base,
                state: Rc::downgrade(&state),
            }),
            renderer: Gd::from_init_fn(|base| RendererAPI {
                base,
                state: Rc::downgrade(&state),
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
    fn open(&self, viewport: Gd<godot::classes::Viewport>) -> Gd<ActionResult> {
        self.close();

        let builder = match addon::content::load_builder() {
            Ok(builder) => builder,
            Err(error) => {
                godot_error!("{error}");
                return fail(ErrorCode::CONTENT_ERROR, &error);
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
        if let Err(e) = addon::inventory::initialize(&mut context.dataflow) {
            return fail(ErrorCode::CONTENT_ERROR, &format!("{e:?}"));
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
        if let Err(e) = addon::AutomationSystem::process(&mut context.dataflow, ticks) {
            godot_error!("{e:?}");
            return;
        }

        // player system
        if PlayerSystem::current(&context.dataflow).is_some()
            && let Err(e) = addon::PlayerSystem::process(&mut context.dataflow, delta_secs)
        {
            godot_error!("{e:?}");
            return;
        }
        addon::ParticleSystem::process(&mut context.dataflow, delta_secs);
        addon::ItemEntitySystem::process(&mut context.dataflow, delta_secs);
        // animal system
        if let Err(e) = addon::AnimalSystem::process(&mut context.dataflow, delta_secs) {
            godot_error!("{e:?}");
            return;
        }

        let collected = addon::inventory::drain_events(&context.dataflow);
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
    state: Weak<Shared>,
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
        if let Err(e) = addon::GeneratorSystem::generate(&mut context.dataflow, rect) {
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
    state: Weak<Shared>,
}

#[godot_api]
impl PlayerAPI {
    #[func]
    fn spawn(&self) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        if PlayerSystem::location(f).is_some() {
            return fail(ErrorCode::ALREADY_EXISTS, "Player already spawned");
        }
        match addon::PlayerSpawnSystem::spawn(f) {
            Ok(_) => ok(),
            Err(e) => fail(ErrorCode::INTERNAL_ERROR, &format!("{e:?}")),
        }
    }

    #[func]
    fn exists(&self) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        PlayerSystem::location(f).is_some()
    }

    #[func]
    fn get_position(&self) -> Vector2 {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        PlayerSystem::location(f).map_or(Vector2::ZERO, |p| Vector2::new(p.x, p.y))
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
        if let Err(e) = addon::PlayerSystem::queue_input(&mut context.dataflow, input) {
            godot_error!("{e:?}")
        }
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct CatalogAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
}

#[godot_api]
impl CatalogAPI {
    #[func]
    fn get_item(&self, item_id: i64) -> Option<Gd<ItemInfo>> {
        session!(self, game, Default::default());
        game.items.get(&item_id).cloned()
    }

    #[func]
    fn get_items(&self) -> Array<Gd<ItemInfo>> {
        session!(self, game, Default::default());
        game.items.values().cloned().collect()
    }

    #[func]
    fn get_block(&self, block_type_id: i64) -> Option<Gd<BlockInfo>> {
        session!(self, game, Default::default());
        game.blocks.get(&block_type_id).cloned()
    }

    #[func]
    fn get_blocks(&self) -> Array<Gd<BlockInfo>> {
        session!(self, game, Default::default());
        game.blocks.values().cloned().collect()
    }

    #[func]
    fn get_recipe(&self, recipe_id: i64) -> Option<Gd<RecipeInfo>> {
        session!(self, game, Default::default());
        game.recipes.get(&recipe_id).cloned()
    }

    #[func]
    fn get_recipes(&self) -> Array<Gd<RecipeInfo>> {
        session!(self, game, Default::default());
        game.recipes.values().cloned().collect()
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct InventoryAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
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
    ) -> Gd<TransferResult> {
        session!(self, game, transfer(closed(), 0));
        let f = &mut game.context.dataflow;
        if !game.items.contains_key(&item_id)
            || !(1..=u32::MAX as i64).contains(&amount)
            || !(0..InventorySlot::COUNT).contains(&slot_id)
        {
            return transfer(invalid(), 0);
        }
        match inventory::transfer_equipment(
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
    fn get_global_items(&self) -> Array<Gd<ItemStack>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        stacks(inventory::global_items(f))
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
    ) -> Gd<TransferResult> {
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
    ) -> Gd<TransferResult> {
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
    state: Weak<Shared>,
}

#[godot_api]
impl SelectionAPI {
    #[func]
    fn inspect(&self, mode: i64, world_position: Vector2) -> Option<Gd<SelectionInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        selection(f, mode, world_position)
    }

    #[func]
    fn can_harvest(&self, mode: i64, world_position: Vector2) -> bool {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        selection(f, mode, world_position).is_some_and(|x| x.bind().harvestable)
    }

    #[func]
    fn harvest(&self, mode: i64, world_position: Vector2) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        if !(SelectionMode::TILE..SelectionMode::COUNT).contains(&mode) {
            return invalid();
        }
        action(
            addon::SelectionSystem::harvest(f, mode as i32, vec(world_position)),
            ErrorCode::INVALID_OPERATION,
        )
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct EquipmentAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
}

#[godot_api]
impl EquipmentAPI {
    #[func]
    fn get_all(&self) -> Array<Gd<EquipmentState>> {
        session!(self, game, Default::default());
        let f = &game.context.dataflow;
        equipment::equipment_states(f)
            .into_iter()
            .map(|(p, kind, status)| {
                EquipmentState::make(Vector2i::new(p.x, p.y), kind.into(), status.into())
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
    fn get_info(&self, cell: Vector2i) -> Option<Gd<EquipmentInfo>> {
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
    fn place(&self, block_type_id: i64, cell: Vector2i) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        if !game.blocks.contains_key(&block_type_id) {
            return invalid();
        }
        action(
            equipment::place(f, block_type_id as u16, cellv(cell)),
            ErrorCode::PLACEMENT_BLOCKED,
        )
    }

    #[func]
    fn remove(&self, cell: Vector2i) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(
            equipment::remove(f, cellv(cell)),
            ErrorCode::INVALID_OPERATION,
        )
    }

    #[func]
    fn set_enabled(&self, cell: Vector2i, enabled: bool) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(
            equipment::enable(f, cellv(cell), enabled),
            ErrorCode::INVALID_OPERATION,
        )
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct LogisticsAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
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
    fn connect_line(&self, path: Array<Vector2i>) -> Gd<LineResult> {
        session!(
            self,
            game,
            LineResult::make(
                false,
                ErrorCode::NOT_INITIALIZED,
                "Not initialized".into(),
                -1
            )
        );
        let f = &mut game.context.dataflow;
        match logistics::link(f, route(path)) {
            Ok(id) => LineResult::make(true, 0, GString::new(), id),
            Err(e) => {
                let (code, message) = reason(e, ErrorCode::INVALID_CONNECTION);
                LineResult::make(false, code, message.into(), -1)
            }
        }
    }

    #[func]
    fn remove_line(&self, line_id: i64) -> Gd<ActionResult> {
        session!(self, game, closed());
        let f = &mut game.context.dataflow;
        action(logistics::unlink(f, line_id), ErrorCode::NOT_FOUND)
    }

    #[func]
    fn get_line(&self, line_id: i64) -> Option<Gd<LineInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        logistics::lines(f, Some(line_id)).get(0)
    }

    #[func]
    fn get_lines(&self) -> Array<Gd<LineInfo>> {
        session!(self, game, Default::default());
        let f = &mut game.context.dataflow;
        logistics::lines(f, None)
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct CraftingAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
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
    fn craft(&self, recipe_id: i64) -> Gd<ActionResult> {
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
    fn get_preview(&self, recipe_id: i64) -> Option<Gd<CraftPreview>> {
        session!(self, game, None);
        game.recipes.get(&recipe_id)?;
        let p = crafting::plan(&game.context.dataflow, recipe_id as usize);
        let (code, msg) = p.error.map_or((ErrorCode::OK, ""), craft_error);
        Some(CraftPreview::make(
            recipe_id,
            p.error.is_none(),
            code,
            msg.into(),
            p.score as i64,
            p.limit.into(),
            stacks(&p.consumed),
            p.machines.into_iter().map(i32::from).collect(),
            stacks(&p.produced),
        ))
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct RendererAPI {
    base: Base<RefCounted>,
    state: Weak<Shared>,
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
