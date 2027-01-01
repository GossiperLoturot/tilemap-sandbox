use glam::*;
use godot::prelude::*;
use native_core as core;

use crate::addon::interaction::{
    self, InteractionInput as ActionInput, InteractionResource, InteractionSystem,
    InteractionTarget as Target,
};
use crate::addon::{
    CommandError, animal, automation, content, crafting, equipment, generator, inventory,
    item_entity, logistics, particle, player, selection,
};
use crate::types;
use core::dataflow::Dataflow;
use types::InventoryTarget;
use types::{
    ActionResult, ErrorCode, InteractionInfo, InteractionInput, InteractionResult,
    InteractionTarget,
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

type Shared = std::cell::RefCell<Option<Game>>;

struct Game {
    context: core::Context,
    items: std::collections::BTreeMap<i64, Gd<types::ItemInfo>>,
    blocks: std::collections::BTreeMap<i64, Gd<types::BlockInfo>>,
    recipes: std::collections::BTreeMap<i64, Gd<types::RecipeInfo>>,
    session: u64,
    watches: std::collections::HashMap<u64, (Gd<types::InventoryTarget>, u64)>,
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
        let mut game = Self {
            session: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            watches: Default::default(),
            items,
            blocks,
            recipes,
            context,
        };
        game.context
            .dataflow
            .find_resources::<interaction::InteractionDefinitions>()
            .unwrap()
            .borrow_mut()
            .unwrap()
            .session = game.session;
        game.bag(None, 0);
        game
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
        InteractionTarget::make(f, Target::new(f, m as usize, s.id)?),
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
    let path: PackedVector2Array = l.path.into_iter().map(|p| Vector2::new(p.x, p.y)).collect();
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
    vehicle: Gd<VehicleAPI>,
    #[var(no_set)]
    entity: Gd<EntityAPI>,
    #[var(no_set)]
    interaction: Gd<InteractionAPI>,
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
            entity: Gd::from_init_fn(|base| EntityAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            vehicle: Gd::from_init_fn(|base| VehicleAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
            interaction: Gd::from_init_fn(|base| InteractionAPI {
                base,
                state: std::rc::Rc::downgrade(&state),
            }),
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

        context
            .dataflow
            .find_resources::<crate::addon::movement::MovementResource>()
            .unwrap()
            .borrow_mut()
            .unwrap()
            .begin_frame(delta_secs);
        let walking = context
            .dataflow
            .find_resources::<InteractionResource>()
            .unwrap()
            .borrow()
            .unwrap()
            .walk();
        // player system
        if player::PlayerSystem::current(&context.dataflow).is_some()
            && let Err(e) =
                player::PlayerSystem::process(&mut context.dataflow, delta_secs, walking)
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

        InteractionSystem::process(&mut context.dataflow, delta_secs);
        let collected = inventory::drain_events(&context.dataflow);
        let mut changes = vec![];
        g.watches.retain(|&id, (t, old)| {
            if resolve(&context.dataflow, g.session, t) != Some(id) {
                return false;
            }
            let v = context.dataflow.get_inventory(id).unwrap().version;
            if *old != v {
                *old = v;
                changes.push((t.clone(), v));
            }
            true
        });
        drop(state);
        for (t, v) in changes {
            notify(
                &self.inventory,
                "changed",
                &[t.to_variant(), (v as i64).to_variant()],
            )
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
    fn get_target(&self) -> Option<Gd<types::InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(f, actor(f).ok()?))
    }
    #[func]
    fn get_control_target(&self) -> Option<Gd<InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(
            f,
            f.find_resources::<InteractionResource>()
                .unwrap()
                .borrow()
                .unwrap()
                .mount
                .vehicle()
                .filter(|t| t.valid(f))
                .unwrap_or(actor(f).ok()?),
        ))
    }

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

fn resolve(f: &Dataflow, session: u64, target: &Gd<InventoryTarget>) -> Option<u64> {
    let r = target.bind();
    if r.session != session {
        return None;
    }
    let Some(owner) = &r.owner else {
        return inventory::global(f);
    };
    let t = owner.bind().live(f)?;
    if !t.valid(f) {
        return None;
    }
    match t.kind() {
        2 => {
            let b = f.get_block(t.id()).ok()?;
            let resource = f.find_resources::<equipment::EquipmentResource>().ok()?;
            let eq = resource.borrow().ok()?;
            eq.definition(b.archetype_id)?
                .inventory(f, t.id(), r.slot_id.try_into().ok()?)
        }
        3 if r.slot_id == types::InventorySlot::CARGO => f.get_entity_inventory(t.id(), 0),
        _ => None,
    }
}
impl Game {
    fn bag(
        &mut self,
        owner: Option<Gd<InteractionTarget>>,
        slot_id: i64,
    ) -> Option<Gd<InventoryTarget>> {
        let t = Gd::from_object(InventoryTarget {
            owner,
            slot_id,
            session: self.session,
        });
        let id = resolve(&self.context.dataflow, self.session, &t)?;
        let v = self.context.dataflow.get_inventory(id).ok()?.version;
        if let Some((old, _)) = self.watches.get(&id)
            && resolve(&self.context.dataflow, self.session, old) == Some(id)
        {
            return Some(old.clone());
        }
        self.watches.insert(id, (t.clone(), v));
        Some(t)
    }
}
#[godot_api]
impl InventoryAPI {
    #[signal]
    fn changed(target: Gd<InventoryTarget>, version: i64);
    #[signal]
    fn item_collected(item_id: i64, amount: i64);
    #[func]
    fn get_global(&self) -> Option<Gd<InventoryTarget>> {
        session!(self, g, None);
        g.bag(None, 0)
    }
    #[func]
    fn get_target(
        &self,
        owner: Gd<InteractionTarget>,
        slot_id: i64,
    ) -> Option<Gd<InventoryTarget>> {
        session!(self, g, None);
        g.bag(Some(owner), slot_id)
    }
    #[func]
    fn get_items(&self, target: Gd<InventoryTarget>) -> Array<Gd<types::ItemStack>> {
        session!(self, g, Array::new());
        let f = &g.context.dataflow;
        resolve(f, g.session, &target)
            .and_then(|id| f.get_inventory(id).ok())
            .map_or_else(Array::new, |v| types::stacks(&v.stacks))
    }
    #[func]
    fn get_version(&self, target: Gd<InventoryTarget>) -> i64 {
        session!(self, g, -1);
        let f = &g.context.dataflow;
        resolve(f, g.session, &target)
            .and_then(|id| f.get_inventory(id).ok())
            .map_or(-1, |v| v.version as i64)
    }
    #[func]
    fn get_stack_limit(&self, target: Gd<InventoryTarget>) -> i64 {
        session!(self, g, 0);
        let f = &g.context.dataflow;
        resolve(f, g.session, &target)
            .and_then(|id| f.get_inventory(id).ok())
            .and_then(|v| f.get_inventory_archetype(v.archetype_id).ok())
            .map_or(0, |v| v.max_stack as i64)
    }
    #[func]
    fn get_amount(&self, target: Gd<InventoryTarget>, item_id: i64) -> i64 {
        session!(self, g, 0);
        let f = &g.context.dataflow;
        resolve(f, g.session, &target)
            .and_then(|id| f.get_item_amount(id, item_id.try_into().ok()?).ok())
            .unwrap_or(0) as i64
    }
    #[func]
    fn transfer(
        &self,
        source: Gd<InventoryTarget>,
        destination: Gd<InventoryTarget>,
        item_id: i64,
        amount: i64,
    ) -> Gd<types::TransferResult> {
        session!(self, g, transfer(closed(), 0));
        let f = &mut g.context.dataflow;
        let bad = || transfer(invalid(), 0);
        let (Some(src), Some(dst), Some(bag)) = (
            resolve(f, g.session, &source),
            resolve(f, g.session, &destination),
            inventory::global(f),
        ) else {
            return bad();
        };
        if !g.items.contains_key(&item_id) || !(1..=u32::MAX as i64).contains(&amount) || src == dst
        {
            return bad();
        }
        let (other, id, dir) = if src == bag {
            (destination, dst, inventory::Direction::Deposit)
        } else if dst == bag {
            (source, src, inventory::Direction::Withdraw)
        } else {
            return bad();
        };
        let r = other.bind();
        let Some(owner) = &r.owner else { return bad() };
        let Some(t) = owner.bind().live(f) else {
            return bad();
        };
        let result = if t.kind() == 2 {
            equipment::transfer(
                f,
                t.cell(f),
                r.slot_id as u16,
                item_id as u16,
                amount as u32,
                dir,
            )
        } else {
            if let Err(e) = actor(f).and_then(|a| {
                f.find_resources::<InteractionResource>()
                    .unwrap()
                    .borrow()
                    .unwrap()
                    .preview(f, a, t, "cargo", Default::default())
            }) {
                return transfer(action(Err(e), ErrorCode::INVALID_OPERATION), 0);
            }
            inventory::transfer(f, bag, id, item_id as u16, amount as u32, dir)
        };
        match result {
            Ok(n) => transfer(ok(), n),
            Err(e) => transfer_error(e),
        }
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
    fn preview_connection(&self, path: Array<Vector2i>) -> Option<Gd<types::LinePreview>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        let (err, cost, duration) = match logistics::plan_connection(f, &route(path)) {
            Ok((_, _, c, d)) => (logistics::check_cost(f, c).err(), types::stacks(&[c]), d),
            Err(e) => (Some(e), Array::new(), 0),
        };
        let (code, msg) = err.map_or((0, ""), |e| reason(e, ErrorCode::INVALID_CONNECTION));
        Some(types::LinePreview::make(
            code == 0,
            code,
            msg.into(),
            cost,
            duration.into(),
        ))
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
        logistics::lines(f, Some(line_id))
            .into_iter()
            .next()
            .map(line)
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
    fn preview(&self, recipe_id: i64) -> Option<Gd<types::CraftPreview>> {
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

fn actor(f: &Dataflow) -> Result<Target, CommandError> {
    player::PlayerSystem::current(f)
        .and_then(|id| Target::new(f, 3, id))
        .ok_or(CommandError::NotFound("No player"))
}
fn read_input(i: Option<Gd<InteractionInput>>) -> Result<ActionInput, CommandError> {
    let Some(i) = i else {
        return Ok(Default::default());
    };
    let i = i.bind();
    if !i.position.is_finite() || !i.direction.is_finite() || !i.strength.is_finite() {
        return Err("Invalid input".into());
    }
    Ok(ActionInput {
        position: vec(i.position),
        direction: vec(i.direction),
        strength: i.strength,
    })
}
#[derive(GodotClass)]
#[class(no_init)]
pub struct InteractionAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}
enum RequestMode {
    Preview,
    Execute,
    Begin,
}
#[godot_api]
impl InteractionAPI {
    #[func]
    fn item(&self, item_id: i64) -> Option<Gd<InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(
            f,
            Target::new(f, 0, item_id.try_into().ok()?)?,
        ))
    }
    #[func]
    fn tile(&self, cell: Vector2i) -> Option<Gd<InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(
            f,
            Target::new(f, 1, *f.find_tile_with_point(cellv(cell))?)?,
        ))
    }
    #[func]
    fn block(&self, cell: Vector2i) -> Option<Gd<InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(
            f,
            Target::new(f, 2, *f.find_block_with_point(cellv(cell))?)?,
        ))
    }
    #[func]
    fn entity(&self, entity_id: i64) -> Option<Gd<InteractionTarget>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        Some(InteractionTarget::make(
            f,
            Target::new(f, 3, entity_id.try_into().ok()?)?,
        ))
    }
    #[func]
    fn get_actions(&self, target: Gd<InteractionTarget>) -> Array<Gd<InteractionInfo>> {
        session!(self, g, Array::new());
        let f = &g.context.dataflow;
        let Some(t) = target.bind().live(f) else {
            return Array::new();
        };
        let cell = f.find_resources::<InteractionResource>().unwrap();
        let resource = cell.borrow().unwrap();
        resource
            .actions(f, t)
            .into_iter()
            .map(|d| {
                let (code, msg) = actor(f)
                    .and_then(|a| resource.check(f, a, t, &d))
                    .err()
                    .map_or((0, ""), |e| reason(e, ErrorCode::INVALID_OPERATION));
                InteractionInfo::make(
                    d.id.as_str().into(),
                    if d.title.is_empty() {
                        d.id.as_str()
                    } else {
                        d.title.as_str()
                    }
                    .into(),
                    d.input as i64,
                    d.trigger as i64,
                    code == 0,
                    code,
                    msg.into(),
                )
            })
            .collect()
    }
    fn start(
        &self,
        t: Gd<InteractionTarget>,
        id: StringName,
        i: Option<Gd<InteractionInput>>,
        mode: RequestMode,
    ) -> Result<i64, CommandError> {
        session!(self, g, Err("Closed".into()));
        let f = &mut g.context.dataflow;
        let t = t
            .bind()
            .live(f)
            .ok_or(CommandError::NotFound("Target removed"))?;
        let id = id.to_string();
        if i.is_none()
            && f.find_resources::<InteractionResource>()
                .unwrap()
                .borrow()
                .unwrap()
                .actions(f, t)
                .iter()
                .any(|d| d.id == id && d.input != interaction::InputKind::None)
        {
            return Err("Input required".into());
        }
        let actor = actor(f)?;
        let input = read_input(i)?;
        match mode {
            RequestMode::Begin => InteractionSystem::start(f, actor, t, &id, input, true),
            RequestMode::Execute => InteractionSystem::start(f, actor, t, &id, input, false),
            RequestMode::Preview => f
                .find_resources::<InteractionResource>()
                .unwrap()
                .borrow()
                .unwrap()
                .preview(f, actor, t, &id, input)
                .map(|_| 0),
        }
    }
    #[func]
    fn execute(
        &self,
        target: Gd<InteractionTarget>,
        action_id: StringName,
        input: Option<Gd<InteractionInput>>,
    ) -> Gd<ActionResult> {
        self.instant(target, action_id, input, RequestMode::Execute)
    }
    #[func]
    fn preview(
        &self,
        target: Gd<InteractionTarget>,
        action_id: StringName,
        input: Option<Gd<InteractionInput>>,
    ) -> Gd<ActionResult> {
        self.instant(target, action_id, input, RequestMode::Preview)
    }
    fn instant(
        &self,
        target: Gd<InteractionTarget>,
        id: StringName,
        input: Option<Gd<InteractionInput>>,
        mode: RequestMode,
    ) -> Gd<ActionResult> {
        let code = if id.to_string() == "place" {
            ErrorCode::PLACEMENT_BLOCKED
        } else {
            ErrorCode::INVALID_OPERATION
        };
        action(self.start(target, id, input, mode).map(|_| ()), code)
    }
    #[func]
    fn begin(
        &self,
        target: Gd<InteractionTarget>,
        action_id: StringName,
        input: Option<Gd<InteractionInput>>,
    ) -> Gd<InteractionResult> {
        match self.start(target, action_id, input, RequestMode::Begin) {
            Ok(h) => InteractionResult::make(true, 0, GString::new(), h),
            Err(e) => {
                let (c, m) = reason(e, ErrorCode::INVALID_OPERATION);
                InteractionResult::make(false, c, m.into(), -1)
            }
        }
    }
    fn change(&self, h: i64, i: Option<Gd<InteractionInput>>, cancel: bool) -> Gd<ActionResult> {
        session!(self, g, closed());
        let f = &mut g.context.dataflow;
        action(
            actor(f).and_then(|a| {
                f.find_resources::<InteractionResource>()
                    .unwrap()
                    .borrow_mut()
                    .unwrap()
                    .change(f, a, h, i.map(|x| read_input(Some(x))).transpose()?, cancel)
            }),
            ErrorCode::INVALID_OPERATION,
        )
    }
    #[func]
    fn update(&self, handle: i64, input: Gd<InteractionInput>) -> Gd<ActionResult> {
        self.change(handle, Some(input), false)
    }
    #[func]
    fn end(&self, handle: i64) -> Gd<ActionResult> {
        self.change(handle, None, false)
    }
    #[func]
    fn cancel(&self, handle: i64) -> Gd<ActionResult> {
        self.change(handle, None, true)
    }
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct EntityAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}
#[godot_api]
impl EntityAPI {
    #[func]
    fn exists(&self, target: Gd<InteractionTarget>) -> bool {
        session!(self, g, false);
        let f = &g.context.dataflow;
        let Some(t) = target.bind().live(f) else {
            return false;
        };
        matches!(t, Target::Entity(_))
    }
    #[func]
    fn get_info(&self, target: Gd<InteractionTarget>) -> Option<Gd<types::EntityInfo>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        let t = target.bind().live(f)?;
        if !matches!(t, Target::Entity(_)) {
            return None;
        }
        let e = f.get_entity(t.id()).ok()?;
        let a = f.get_entity_archetype(e.archetype_id).ok()?;
        let (v, d) = f
            .find_resources::<crate::addon::movement::MovementResource>()
            .ok()?
            .borrow()
            .ok()?
            .motion(t.id());
        let pos = |p: Vec2| Vector2::new(p.x, p.y);
        let damage = a.collision_rect.is_some();
        let cell = f.find_resources::<InteractionResource>().ok()?;
        let resource = cell.borrow().ok()?;
        let mount = if resource.mount.rider() == Some(t) {
            resource
                .mount
                .vehicle()
                .filter(|m| m.valid(f))
                .map(|m| InteractionTarget::make(f, m))
        } else {
            None
        };
        Some(types::EntityInfo::make(
            t.id() as i64,
            e.archetype_id.into(),
            a.display_name.as_str().into(),
            pos(e.coord),
            pos(v),
            pos(d),
            if damage {
                resource.combat.health(t).into()
            } else {
                -1
            },
            if damage { 100 } else { -1 },
            damage,
            mount,
        ))
    }
}
#[derive(GodotClass)]
#[class(no_init)]
pub struct VehicleAPI {
    base: Base<RefCounted>,
    state: std::rc::Weak<Shared>,
}
#[godot_api]
impl VehicleAPI {
    #[func]
    fn get_info(&self, target: Gd<InteractionTarget>) -> Option<Gd<types::VehicleInfo>> {
        session!(self, g, None);
        let f = &g.context.dataflow;
        let t = target.bind().live(f)?;
        let cell = f.find_resources::<InteractionResource>().ok()?;
        let sys = cell.borrow().ok()?;
        if t.kind() != 3
            || !sys.actions(&g.context.dataflow, t).iter().any(|d| {
                matches!(
                    d.behavior,
                    interaction::Behavior::Mount | interaction::Behavior::Dismount
                )
            })
        {
            return None;
        }
        let aim = sys.mount.aim.get(&t).copied().unwrap_or_default();
        Some(types::VehicleInfo::make(
            t.id() as i64,
            sys.mount.vehicle() == Some(t),
            sys.mount.light.contains(&t),
            Vector2::new(aim.x, aim.y),
            if sys.mount.vehicle() == Some(t) {
                sys.mount
                    .rider()
                    .map(|r| InteractionTarget::make(&g.context.dataflow, r))
            } else {
                None
            },
            g.context.dataflow.get_entity_inventory(t.id(), 0).is_some(),
        ))
    }
}
