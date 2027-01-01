use super::vehicle::VehicleResource;
use crate::addon::{
    CommandError as Error, breakable, equipment, inventory, movement,
    selection::{Selection, SelectionMode, SelectionSystem},
};
use core::dataflow::{BlockId, Dataflow, EntityId, EventHandler, ItemStack, Resource, TileId};
use glam::*;
use native_core as core;
use std::collections::{BTreeMap, HashMap, HashSet};
type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InteractionTarget {
    Item(u16),
    Tile(TileId),
    Block(BlockId),
    Entity(EntityId),
}
impl InteractionTarget {
    pub fn new(dataflow: &Dataflow, kind: usize, id: u64) -> Option<Self> {
        let target = match kind {
            0 => Self::Item(id.try_into().ok()?),
            1 => Self::Tile(id),
            2 => Self::Block(id),
            3 => Self::Entity(id),
            _ => return None,
        };
        target.valid(dataflow).then_some(target)
    }
    pub fn kind(self) -> usize {
        match self {
            Self::Item(_) => 0,
            Self::Tile(_) => 1,
            Self::Block(_) => 2,
            Self::Entity(_) => 3,
        }
    }
    pub fn id(self) -> u64 {
        match self {
            Self::Item(id) => id.into(),
            Self::Tile(id) | Self::Block(id) | Self::Entity(id) => id,
        }
    }
    pub fn valid(self, dataflow: &Dataflow) -> bool {
        match self {
            Self::Item(id) => dataflow.get_item_archetype(id).is_ok(),
            Self::Tile(id) => dataflow.get_tile(id).is_ok(),
            Self::Block(id) => dataflow.get_block(id).is_ok(),
            Self::Entity(id) => dataflow.get_entity(id).is_ok(),
        }
    }
    pub fn cell(self, dataflow: &Dataflow) -> IVec2 {
        match self.kind() {
            1 => dataflow.get_tile(self.id()).ok().map(|x| x.coord),
            2 => dataflow.get_block(self.id()).ok().map(|x| x.coord),
            _ => None,
        }
        .unwrap_or_default()
    }
    fn archetype(self, dataflow: &Dataflow) -> u16 {
        match self.kind() {
            1 => dataflow.get_tile(self.id()).unwrap().archetype_id,
            2 => dataflow.get_block(self.id()).unwrap().archetype_id,
            3 => dataflow.get_entity(self.id()).unwrap().archetype_id,
            _ => self.id() as u16,
        }
    }
    fn selection(self, dataflow: &Dataflow) -> Option<Selection> {
        let m = if self.kind() == 1 {
            SelectionMode::Tile
        } else {
            SelectionMode::Block
        };
        SelectionSystem::select(
            dataflow,
            m,
            self.cell(dataflow).as_vec2() + Vec2::splat(0.5),
        )
        .filter(|s| s.id == self.id() && s.is_breakable())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behavior {
    Melee,
    Consume,
    Shoot,
    Harvest,
    Mount,
    Dismount,
    Light,
    VehicleMove,
    Brake,
    Aim,
    Walk,
    Cargo,
    Place,
    Break,
    Remove,
    Activate,
    Deactivate,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Instant,
    Hold,
    Release,
    Continuous,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    #[default]
    None,
    Position,
    Direction,
    Strength,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct InteractionDef {
    pub id: String,
    pub behavior: Behavior,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub trigger: Trigger,
    #[serde(default)]
    pub input: InputKind,
    #[serde(skip)]
    pub output: Option<u16>,
    pub item: Option<String>,
}
impl InteractionDef {
    fn simple(id: &str, behavior: Behavior) -> Self {
        Self {
            id: id.into(),
            behavior,
            title: id.into(),
            channel: String::new(),
            trigger: Trigger::Instant,
            input: InputKind::None,
            output: None,
            item: None,
        }
    }
}
#[derive(Default)]
pub struct InteractionDefinitions {
    pub session: u64,
    actions: HashMap<(usize, u16), Vec<InteractionDef>>,
    pub projectile: Option<u16>,
}
impl Resource for InteractionDefinitions {}
pub fn session(dataflow: &Dataflow) -> u64 {
    dataflow
        .find_resources::<InteractionDefinitions>()
        .unwrap()
        .borrow()
        .unwrap()
        .session
}
impl InteractionDefinitions {
    pub fn register_place(&mut self, item: u16, kind: u16) -> std::result::Result<(), String> {
        let list = self.actions.entry((0, item)).or_default();
        if list.iter().any(|action| action.id == "place") {
            return Err(format!("Ambiguous placement item {item}"));
        }
        let mut place = InteractionDef::simple("place", Behavior::Place);
        place.input = InputKind::Position;
        place.output = Some(kind);
        list.push(place);
        Ok(())
    }
    pub fn add(
        &mut self,
        k: usize,
        id: u16,
        actions: &[InteractionDef],
    ) -> std::result::Result<(), String> {
        let mut seen = HashSet::new();
        for action in actions {
            let valid = match (k, action.behavior) {
                (0, Behavior::Melee) => {
                    action.input == InputKind::Position && action.trigger == Trigger::Instant
                }
                (0, Behavior::Consume) => action.trigger == Trigger::Instant,
                (0 | 3, Behavior::Shoot) => {
                    action.input == InputKind::Position && action.trigger != Trigger::Continuous
                }
                (2, Behavior::Harvest) => {
                    action.output.is_some() && action.trigger == Trigger::Instant
                }
                (3, Behavior::Mount | Behavior::Dismount | Behavior::Light) => {
                    action.trigger == Trigger::Instant
                }
                (3, Behavior::VehicleMove) => {
                    action.trigger == Trigger::Continuous && action.input == InputKind::Direction
                }
                (3, Behavior::Brake) => {
                    action.trigger == Trigger::Continuous && action.input == InputKind::Strength
                }
                (3, Behavior::Aim) => {
                    action.trigger == Trigger::Continuous && action.input == InputKind::Position
                }
                _ => false,
            };
            if !valid
                || (k == 2
                    && matches!(
                        action.id.as_str(),
                        "remove" | "activate" | "deactivate" | "break"
                    ))
                || action.id.is_empty()
                || !seen.insert(&action.id)
            {
                return Err(format!("Invalid interaction {}", action.id));
            }
        }
        if !actions.is_empty() {
            self.actions.insert((k, id), actions.to_vec());
        }
        Ok(())
    }
}
#[derive(Default, Clone, Copy)]
pub struct InteractionInput {
    pub position: Vec2,
    pub direction: Vec2,
    pub strength: f32,
}
#[derive(Clone)]
struct ActiveInteraction {
    actor: InteractionTarget,
    target: InteractionTarget,
    definition: InteractionDef,
    input: InteractionInput,
    elapsed: f32,
}
#[derive(Default)]
pub struct InteractionResource {
    pub mount: VehicleResource,
    active: BTreeMap<i64, ActiveInteraction>,
    cooldowns: HashMap<(InteractionTarget, String), f32>,
    pub combat: super::combat::CombatResource,
}
impl InteractionResource {
    pub fn actions(&self, dataflow: &Dataflow, target: InteractionTarget) -> Vec<InteractionDef> {
        if !target.valid(dataflow) {
            return vec![];
        }
        let mut out = dataflow
            .find_resources::<InteractionDefinitions>()
            .ok()
            .and_then(|r| {
                r.borrow()
                    .ok()?
                    .actions
                    .get(&(target.kind(), target.archetype(dataflow)))
                    .cloned()
            })
            .unwrap_or_default();
        if matches!(target.kind(), 1 | 2) && target.selection(dataflow).is_some() {
            out.push(InteractionDef::simple("break", Behavior::Break))
        }
        if matches!(target, InteractionTarget::Block(_))
            && let Some(e) = equipment::inspect(dataflow, target.cell(dataflow))
        {
            out.push(InteractionDef::simple("remove", Behavior::Remove));
            out.push(if e.enabled {
                InteractionDef::simple("deactivate", Behavior::Deactivate)
            } else {
                InteractionDef::simple("activate", Behavior::Activate)
            })
        }
        out.retain(|definition| {
            target.kind() != 3
                || if self.mount.vehicle() == Some(target) {
                    definition.behavior != Behavior::Mount
                } else {
                    definition.behavior == Behavior::Mount
                }
        });
        if matches!(target, InteractionTarget::Entity(_)) {
            if dataflow.get_entity_inventory(target.id(), 0).is_some() {
                out.push(InteractionDef::simple("cargo", Behavior::Cargo))
            }
            if self.mount.vehicle().is_none()
                && super::player::PlayerSystem::current(dataflow) == Some(target.id())
            {
                let mut definition = InteractionDef::simple("move", Behavior::Walk);

                definition.trigger = Trigger::Continuous;
                definition.input = InputKind::Direction;
                out.push(definition)
            }
        }
        out
    }
    pub fn walk(&self) -> Vec2 {
        self.active
            .values()
            .find(|action| action.definition.behavior == Behavior::Walk)
            .map_or(Vec2::ZERO, |action| {
                action.input.direction.clamp_length_max(1.)
            })
    }
    fn key(
        actor: InteractionTarget,
        target: InteractionTarget,
        definition: &InteractionDef,
    ) -> (InteractionTarget, String) {
        (
            if matches!(target, InteractionTarget::Item(_)) {
                actor
            } else {
                target
            },
            if matches!(target, InteractionTarget::Item(_)) {
                "hand".into()
            } else if definition.channel.is_empty() {
                definition.id.clone()
            } else {
                definition.channel.clone()
            },
        )
    }
    pub fn check(
        &self,
        dataflow: &Dataflow,
        actor: InteractionTarget,
        target: InteractionTarget,
        definition: &InteractionDef,
    ) -> Result<()> {
        if !actor.valid(dataflow) || !target.valid(dataflow) {
            return Err(Error::NotFound("Target removed"));
        }
        if matches!(target, InteractionTarget::Item(_))
            && self.mount.rider() == Some(actor)
            && matches!(definition.behavior, Behavior::Melee | Behavior::Shoot)
        {
            return Err("Use vehicle weapons while driving".into());
        }
        if matches!(target, InteractionTarget::Item(_))
            && inventory::amount(dataflow, target.id() as u16) == 0
        {
            return Err(Error::MissingItems("Item unavailable"));
        }
        if matches!(target, InteractionTarget::Entity(_)) {
            if definition.behavior == Behavior::Walk {
                if target != actor {
                    return Err("Invalid walker".into());
                }
            } else if definition.behavior == Behavior::Cargo {
                if dataflow
                    .get_entity(actor.id())
                    .unwrap()
                    .coord
                    .distance(dataflow.get_entity(target.id()).unwrap().coord)
                    > 3.
                    && self.mount.vehicle() != Some(target)
                {
                    return Err("Too far".into());
                }
            } else if definition.behavior == Behavior::Mount {
                if self.mount.vehicle().is_some()
                    || actor == target
                    || dataflow
                        .get_entity(actor.id())
                        .unwrap()
                        .coord
                        .distance(dataflow.get_entity(target.id()).unwrap().coord)
                        > 3.
                {
                    return Err("Cannot mount".into());
                }
            } else if self.mount.vehicle() != Some(target) || self.mount.rider() != Some(actor) {
                return Err("Not driving".into());
            }
        }
        let key = Self::key(actor, target, definition);
        if self.cooldowns.contains_key(&key)
            || self
                .active
                .values()
                .any(|action| Self::key(action.actor, action.target, &action.definition) == key)
        {
            return Err("Action busy".into());
        }
        Ok(())
    }

    pub fn preview(
        &self,
        dataflow: &Dataflow,
        actor: InteractionTarget,
        target: InteractionTarget,
        id: &str,
        input: InteractionInput,
    ) -> Result<InteractionDef> {
        let definition = self
            .actions(dataflow, target)
            .into_iter()
            .find(|definition| definition.id == id)
            .ok_or(Error::NotFound("Unknown action"))?;
        self.check(dataflow, actor, target, &definition)?;

        match definition.behavior {
            Behavior::Place => {
                equipment::placement_item(
                    dataflow,
                    definition.output.unwrap(),
                    input.position.floor().as_ivec2(),
                )?;
            }
            Behavior::Dismount => {
                VehicleResource::exit(dataflow, actor, target)?;
            }
            Behavior::Harvest => {
                let inv =
                    inventory::global(dataflow).ok_or(Error::NotFound("Inventory missing"))?;
                if dataflow
                    .get_item_capacity(inv, definition.output.unwrap())
                    .unwrap_or(0)
                    == 0
                {
                    return Err("Inventory full".into());
                }
            }
            Behavior::Melee | Behavior::Shoot if definition.trigger == Trigger::Instant => {
                let origin = dataflow
                    .get_entity(if matches!(target, InteractionTarget::Entity(_)) {
                        target.id()
                    } else {
                        actor.id()
                    })
                    .unwrap()
                    .coord
                    + Vec2::Y * 0.5;
                if (self
                    .mount
                    .aim
                    .get(&target)
                    .copied()
                    .unwrap_or(input.position)
                    - origin)
                    .try_normalize()
                    .is_none()
                {
                    return Err("Invalid aim".into());
                }
            }
            _ => (),
        }
        Ok(definition)
    }
    fn start(
        &mut self,
        dataflow: &mut Dataflow,
        actor: InteractionTarget,
        target: InteractionTarget,
        id: &str,
        input: InteractionInput,
        begin: bool,
    ) -> Result<i64> {
        let definition = self.preview(dataflow, actor, target, id, input)?;
        if begin != (definition.trigger != Trigger::Instant) {
            return Err("Wrong action trigger".into());
        }
        let action = ActiveInteraction {
            actor,
            target,
            definition,
            input,
            elapsed: 0.,
        };
        if !begin {
            self.perform(dataflow, &action)?;
            return Ok(0);
        }
        static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
        let handle = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if action.definition.behavior == Behavior::Aim {
            self.mount.aim.insert(target, input.position);
        }
        self.active.insert(handle, action);
        Ok(handle)
    }
    fn perform(&mut self, dataflow: &mut Dataflow, action: &ActiveInteraction) -> Result<()> {
        let ActiveInteraction {
            actor,
            target,
            definition,
            input,
            ..
        } = action;
        let p = dataflow
            .get_entity(actor.id())
            .map_err(|_| Error::NotFound("No actor"))?
            .coord;
        let mut delay = 0.;
        match definition.behavior {
            Behavior::Cargo => (),
            Behavior::Mount => {
                self.active.retain(|_, action| {
                    action.actor != *actor
                        || (action.target.kind() != 0
                            && action.definition.behavior != Behavior::Walk)
                });
                self.mount.state = Some((*actor, *target));
            }
            Behavior::Dismount => {
                let dest = VehicleResource::exit(dataflow, *actor, *target)?;
                movement::move_entity(dataflow, actor.id(), dest)
                    .map_err(|_| Error::Rejected("Exit failed"))?;
                self.detach()
            }
            Behavior::Light => {
                if !self.mount.light.insert(*target) {
                    self.mount.light.remove(target);
                }
            }
            Behavior::Place => equipment::place(
                dataflow,
                definition.output.unwrap(),
                input.position.floor().as_ivec2(),
            )?,
            Behavior::Activate | Behavior::Deactivate => equipment::enable(
                dataflow,
                target.cell(dataflow),
                definition.behavior == Behavior::Activate,
            )?,
            Behavior::Harvest | Behavior::Consume => {
                let inv =
                    inventory::global(dataflow).ok_or(Error::NotFound("Inventory missing"))?;
                if let Some(id) = definition.output {
                    dataflow
                        .insert_item(
                            inv,
                            ItemStack {
                                archetype_id: id,
                                amount: 1,
                            },
                        )
                        .map_err(|_| Error::Rejected("Inventory full"))?;
                    delay = 30.;
                } else {
                    dataflow
                        .remove_item(
                            inv,
                            ItemStack {
                                archetype_id: target.id() as u16,
                                amount: 1,
                            },
                        )
                        .map_err(|_| Error::MissingItems("Unavailable"))?;
                    self.combat.heal(*actor);
                }
            }
            Behavior::Melee | Behavior::Shoot => {
                let source = if matches!(target, InteractionTarget::Entity(_)) {
                    *target
                } else {
                    *actor
                };
                let pos = if matches!(target, InteractionTarget::Entity(_)) {
                    dataflow.get_entity(target.id()).unwrap().coord
                } else {
                    p
                } + Vec2::Y * 0.5;
                let aim = if matches!(target, InteractionTarget::Entity(_)) {
                    self.mount
                        .aim
                        .get(target)
                        .copied()
                        .unwrap_or(input.position)
                } else {
                    input.position
                };
                let dir = (aim - pos)
                    .try_normalize()
                    .ok_or(Error::Rejected("Invalid aim"))?;
                if definition.behavior == Behavior::Melee {
                    self.combat.swing(*actor, dir);
                    delay = 0.45
                } else {
                    self.combat.projectiles.shoot(
                        dataflow,
                        source,
                        pos,
                        dir,
                        if definition.trigger == Trigger::Release {
                            action.elapsed.min(1.)
                        } else {
                            1.
                        },
                    )?;
                    delay = 0.25
                }
            }
            _ => return Err("Invalid action".into()),
        }
        if delay > 0. {
            self.cooldowns
                .insert(Self::key(*actor, *target, definition), delay);
        }
        Ok(())
    }
    fn detach(&mut self) {
        self.active
            .retain(|_, action| Some(action.target) != self.mount.vehicle());
        if let Some(target) = self.mount.vehicle() {
            self.mount.aim.remove(&target);
        }
        self.mount.state = None;
    }
    fn live(dataflow: &Dataflow, action: &ActiveInteraction) -> bool {
        action.actor.valid(dataflow)
            && action.target.valid(dataflow)
            && (action.target.kind() != 0
                || inventory::amount(dataflow, action.target.id() as u16) > 0)
    }
    pub fn change(
        &mut self,
        dataflow: &mut Dataflow,
        actor: InteractionTarget,
        handle: i64,
        input: Option<InteractionInput>,
        cancel: bool,
    ) -> Result<()> {
        let action = self
            .active
            .get_mut(&handle)
            .filter(|action| action.actor == actor && Self::live(dataflow, action))
            .ok_or(Error::NotFound("Inactive handle"))?;
        if let Some(i) = input {
            action.input = i;
            if action.definition.behavior == Behavior::Aim {
                self.mount.aim.insert(action.target, i.position);
            }
            return Ok(());
        }
        let action = self.active.remove(&handle).unwrap();
        if action.definition.behavior == Behavior::Aim {
            self.mount.aim.remove(&action.target);
        }
        if !cancel && action.definition.trigger == Trigger::Release {
            self.perform(dataflow, &action)?
        }
        Ok(())
    }
    fn remove(&mut self, target: InteractionTarget) {
        if self
            .mount
            .state
            .is_some_and(|(r, v)| target == r || target == v)
        {
            self.detach()
        }
        self.active
            .retain(|_, action| action.actor != target && action.target != target);
        self.cooldowns.retain(|(owner, _), _| *owner != target);
        self.mount.light.remove(&target);
        self.mount.aim.remove(&target);
        self.combat.remove(target);
    }
    fn process(&mut self, dataflow: &mut Dataflow, delta_secs: f32) -> Vec<EntityId> {
        self.cooldowns.retain(|(target, _), v| {
            *v -= delta_secs;
            *v > 0. && target.valid(dataflow)
        });
        let mut dir = Vec2::ZERO;
        let mut brake = 0.;
        let mut shots = vec![];
        self.active.retain(|_, action| {
            if !Self::live(dataflow, action) {
                return false;
            }
            action.elapsed += delta_secs;
            match action.definition.behavior {
                Behavior::VehicleMove => dir = action.input.direction.clamp_length_max(1.),
                Behavior::Brake => brake = action.input.strength.clamp(0., 1.),
                Behavior::Aim => {
                    self.mount.aim.insert(action.target, action.input.position);
                }
                Behavior::Shoot
                    if action.definition.trigger == Trigger::Hold
                        && !self.cooldowns.contains_key(&Self::key(
                            action.actor,
                            action.target,
                            &action.definition,
                        )) =>
                {
                    shots.push(action.clone())
                }
                _ => (),
            }
            true
        });
        self.mount.drive(dataflow, dir, brake, delta_secs);
        for action in shots {
            let _ = self.perform(dataflow, &action);
        }
        let expired = self
            .combat
            .process(dataflow, delta_secs, self.mount.rider());
        if let (Some(target), Some(r)) = (self.mount.vehicle(), self.mount.rider()) {
            if target.valid(dataflow) && r.valid(dataflow) {
                let _ = movement::move_entity(
                    dataflow,
                    r.id(),
                    dataflow.get_entity(target.id()).unwrap().coord,
                );
            } else {
                self.detach()
            }
        }
        expired
    }
}
impl Resource for InteractionResource {}

// event handlers
pub struct EntityEventHandler;
impl EventHandler<EntityId> for EntityEventHandler {
    fn on_remove(&self, dataflow: &mut Dataflow, id: EntityId) {
        remove_entity(dataflow, id)
    }
}
pub struct BlockEventHandler;
impl EventHandler<BlockId> for BlockEventHandler {
    fn on_remove(&self, dataflow: &mut Dataflow, id: BlockId) {
        remove_block(dataflow, id)
    }
}
pub fn remove_entity(dataflow: &Dataflow, id: EntityId) {
    movement::remove(dataflow, id);
    if let Ok(cell) = dataflow.find_resources::<InteractionResource>() {
        cell.borrow_mut()
            .unwrap()
            .remove(InteractionTarget::Entity(id))
    }
}
pub fn remove_block(dataflow: &Dataflow, id: BlockId) {
    if let Ok(cell) = dataflow.find_resources::<InteractionResource>() {
        cell.borrow_mut()
            .unwrap()
            .remove(InteractionTarget::Block(id))
    }
}

// system
pub struct InteractionSystem;
impl InteractionSystem {
    pub fn process(dataflow: &mut Dataflow, delta_secs: f32) {
        let cell = dataflow.find_resources::<InteractionResource>().unwrap();
        let expired = cell.borrow_mut().unwrap().process(dataflow, delta_secs);
        for id in expired {
            if !inventory::destroy(dataflow, id) {
                cell.borrow_mut().unwrap().combat.restore(id)
            }
        }
    }
    pub fn start(
        dataflow: &mut Dataflow,
        actor: InteractionTarget,
        target: InteractionTarget,
        id: &str,
        input: InteractionInput,
        begin: bool,
    ) -> Result<i64> {
        let cell = dataflow.find_resources::<InteractionResource>().unwrap();
        if !begin && matches!(id, "break" | "remove") {
            let definition = cell
                .borrow()
                .unwrap()
                .preview(dataflow, actor, target, id, input)?;
            match definition.behavior {
                Behavior::Break => breakable::BreakableSystem::break_target(
                    dataflow,
                    target
                        .selection(dataflow)
                        .ok_or(Error::Rejected("Cannot break"))?,
                )?,
                Behavior::Remove => equipment::remove(dataflow, target.cell(dataflow))?,
                _ => return Err("Invalid operation".into()),
            }
            return Ok(0);
        }
        cell.borrow_mut()
            .unwrap()
            .start(dataflow, actor, target, id, input, begin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_core::Rect2;
    use native_core::dataflow::*;
    use std::rc::Rc;
    fn world() -> Dataflow {
        let mut entities = vec![
            EntityInfo {
                display_name: String::new(),
                description: String::new(),
                hint_rect: Rect2::new(-Vec2::ONE, Vec2::ONE),
                collision_rect: Some(Rect2::new(Vec2::new(-0.3, 0.), Vec2::new(0.3, 1.))),
                y_sorting: false
            };
            3
        ];
        entities[2].collision_rect = None;
        let mut f = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            block_field: BlockFieldInfo { blocks: vec![] },
            entity_field: EntityFieldInfo { entities },
            item_storage: ItemStorageInfo {
                items: vec![ItemInfo {
                    kind: ItemKind::Solid,
                    display_name: String::new(),
                    description: String::new(),
                }],
                inventories: vec![InventoryInfo {
                    kind: ItemKind::Solid,
                    max_variety: 16,
                    max_stack: 64,
                }],
            },
            event_handlers: EventHandlers {
                tiles: vec![],
                blocks: vec![],
                entities: vec![
                    Rc::new(EntityEventHandler),
                    Rc::new(inventory::CargoHandler(0)),
                    Rc::new(EntityEventHandler),
                ],
            },
        });
        f.insert_resources(InteractionResource::default()).unwrap();
        let mut defs = InteractionDefinitions {
            projectile: Some(2),
            ..Default::default()
        };
        #[derive(serde::Deserialize)]
        struct World {
            entities: Vec<Kind>,
        }
        #[derive(serde::Deserialize)]
        struct Kind {
            id: String,
            actions: Option<Vec<InteractionDef>>,
        }
        let world: World = toml::from_str(include_str!("../../../content/world.toml")).unwrap();
        let vehicle = world
            .entities
            .into_iter()
            .find(|e| e.id == "entity_vehicle")
            .unwrap();
        defs.add(3, 1, &vehicle.actions.unwrap()).unwrap();
        f.insert_resources(defs).unwrap();
        f
    }
    fn spawn(f: &mut Dataflow, archetype_id: u16, x: f32) -> InteractionTarget {
        let id = f
            .insert_entity(Entity {
                coord: Vec2::X * x,
                archetype_id,
                ..Default::default()
            })
            .unwrap();
        InteractionTarget::new(f, 3, id).unwrap()
    }
    #[test]
    fn vehicle_cargo_survives_exit_and_drops_on_damage() {
        use crate::addon::item_entity::{DropSettings, ItemEntityResource};
        let mut f = world();
        let cell = f.find_resources::<InteractionResource>().unwrap();
        let mut s = cell.borrow_mut().unwrap();
        f.insert_resources(ItemEntityResource::new(
            2,
            DropSettings {
                attraction_radius: 1.,
                attraction_speed: 1.,
                pickup_radius: 0.5,
            },
        ))
        .unwrap();
        let p = spawn(&mut f, 0, 0.);
        let v = spawn(&mut f, 1, 1.);
        let inv = f.get_entity_inventory(v.id(), 0).unwrap();
        f.insert_item(
            inv,
            ItemStack {
                archetype_id: 0,
                amount: 7,
            },
        )
        .unwrap();
        for action in ["mount", "cargo", "dismount"] {
            s.start(&mut f, p, v, action, InteractionInput::default(), false)
                .unwrap();
        }
        assert_eq!(f.get_item_amount(inv, 0).unwrap(), 7);
        movement::move_entity(&mut f, p.id(), Vec2::X * (-5.)).unwrap();
        assert!(
            s.preview(&f, p, v, "cargo", InteractionInput::default())
                .is_err()
        );
        for _ in 0..3 {
            s.combat
                .projectiles
                .shoot(&mut f, p, Vec2::Y * 0.5, Vec2::X, 1.)
                .unwrap();
        }
        drop(s);
        InteractionSystem::process(&mut f, 0.1);
        assert!(!v.valid(&f));
        let drops = f.find_resources::<ItemEntityResource>().unwrap();
        assert_eq!(drops.borrow().unwrap().iter().next().unwrap().1.amount, 7);
    }
    #[test]
    fn movement_is_frame_local_and_removed_with_entity() {
        let mut flow = world();
        flow.insert_resources(movement::MovementResource::default())
            .unwrap();
        let cell = flow.find_resources::<movement::MovementResource>().unwrap();
        let id = spawn(&mut flow, 0, 0.).id();
        cell.borrow_mut().unwrap().begin_frame(0.5);
        movement::move_entity(&mut flow, id, Vec2::X).unwrap();
        movement::move_entity(&mut flow, id, Vec2::ONE).unwrap();
        assert_eq!(
            cell.borrow().unwrap().motion(id),
            (Vec2::splat(2.), Vec2::Y)
        );
        cell.borrow_mut().unwrap().begin_frame(0.5);
        assert_eq!(cell.borrow().unwrap().motion(id), (Vec2::ZERO, Vec2::Y));
        flow.remove_entity(id).unwrap();
        assert_eq!(spawn(&mut flow, 0, 2.).id(), id);
        assert_eq!(cell.borrow().unwrap().motion(id), (Vec2::ZERO, Vec2::ZERO));
    }

    #[test]
    fn vehicle_channels_and_removal() {
        let mut f = world();
        let cell = f.find_resources::<InteractionResource>().unwrap();
        let mut s = cell.borrow_mut().unwrap();
        let p = spawn(&mut f, 0, 0.);
        let v = spawn(&mut f, 1, 1.);
        let input = InteractionInput {
            position: Vec2::X * 10.,
            direction: Vec2::X,
            strength: 0.,
        };
        assert!(s.start(&mut f, p, v, "fire", input, false).is_err());
        s.start(&mut f, p, v, "mount", input, false).unwrap();
        let h = s.start(&mut f, p, v, "move", input, true).unwrap();
        assert!(s.start(&mut f, p, v, "move", input, true).is_err());
        s.start(&mut f, p, v, "aim", input, true).unwrap();
        s.start(&mut f, p, v, "machine_gun", input, true).unwrap();
        s.start(&mut f, p, v, "light", input, false).unwrap();
        drop(s);
        InteractionSystem::process(&mut f, 0.1);
        s = cell.borrow_mut().unwrap();
        assert!(s.mount.light.contains(&v));
        assert_eq!(s.mount.aim[&v], input.position);
        assert!(f.get_entity(p.id()).unwrap().coord.x > 1.);
        assert_eq!(s.combat.health(p), 100);
        s.start(&mut f, p, v, "dismount", input, false).unwrap();
        assert!(s.change(&mut f, p, h, None, false).is_err());
        assert!(s.active.is_empty());
        s.start(&mut f, p, v, "mount", input, false).unwrap();
        let stale = s.start(&mut f, p, v, "move", input, true).unwrap();
        drop(s);
        f.remove_entity(v.id()).unwrap();
        let other = spawn(&mut f, 1, 1.);
        assert_eq!(other.id(), v.id());
        s = cell.borrow_mut().unwrap();
        assert!(s.change(&mut f, p, stale, Some(input), false).is_err());
        assert!(!s.mount.light.contains(&other));
        assert!(s.mount.vehicle().is_none());
        drop(s);
        InteractionSystem::process(&mut f, 0.1);
        s = cell.borrow_mut().unwrap();
        assert!(s.mount.vehicle().is_none() && s.active.is_empty());
        assert_eq!(f.get_entity(other.id()).unwrap().coord, Vec2::X);
        s.start(&mut f, p, other, "mount", input, false).unwrap();
    }
    #[test]
    fn sweep_and_projectile() {
        let mut f = world();
        let cell = f.find_resources::<InteractionResource>().unwrap();
        let mut s = cell.borrow_mut().unwrap();
        let p = spawn(&mut f, 0, 0.);
        let first = spawn(&mut f, 0, 1.);
        let second = spawn(&mut f, 0, 2.);
        let behind = spawn(&mut f, 0, -1.);
        s.combat.swing(p, Vec2::X);
        for _ in 0..5 {
            s.process(&mut f, 0.05);
        }
        assert_eq!(s.combat.health(first), 65);
        assert_eq!(s.combat.health(second), 65);
        assert_eq!(s.combat.health(behind), 100);
        assert!(f.get_entity(first.id()).unwrap().coord.x > 1.);
        // Aim at the new position after knockback.
        let dir = f.get_entity(first.id()).unwrap().coord.normalize();
        s.combat
            .projectiles
            .shoot(&mut f, p, Vec2::Y * 0.5, dir, 1.)
            .unwrap();
        drop(s);
        InteractionSystem::process(&mut f, 0.5);
        s = cell.borrow_mut().unwrap();
        assert_eq!(s.combat.health(first), 30);
        drop(s);
        f.remove_entity(first.id()).unwrap();
        let replacement = spawn(&mut f, 0, 1.);
        assert_eq!(replacement.id(), first.id());
        s = cell.borrow_mut().unwrap();
        assert_eq!(s.combat.health(replacement), 100);
        assert_eq!(s.combat.health(second), 65);
    }
}
