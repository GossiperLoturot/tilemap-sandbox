#[cfg(test)]
use super::PlayerSystem;
use super::{ItemEntitySystem, inventory};
use ahash::AHashMap;
use godot::prelude::{VarDictionary, Vector2i, vdict};
use native_core::dataflow::{
    Block, BlockId, Dataflow, DataflowError, EventHandler, InventoryId, InventoryOwner, ItemStack,
    Resource,
};
use native_core::{IVec2, Vec2};

const INPUT: u16 = crate::types::InventorySlot::INPUT as u16;
const PROCESSING: u16 = crate::types::InventorySlot::PROCESSING as u16;
const OUTPUT: u16 = crate::types::InventorySlot::OUTPUT as u16;

use super::CommandError;
type Outcome = Result<(), CommandError>;

mod industry;
pub(crate) use industry::*;
#[derive(Clone)]
pub(super) struct ProcessInfo {
    pub(super) score: u32,
    pub(super) machine: Option<u16>,
    pub(super) ticks: u32,
    pub(super) take: Vec<ItemStack>,
    pub(super) give: Vec<ItemStack>,
}

pub(super) struct AutomationInfo {
    pub(super) inventory_archetype_id: u16,
    pub(super) role: String,
    pub(super) belt: bool,
    pub(super) item_id: u16,
    pub(super) input: bool,
    pub(super) output: bool,
    pub(super) process: Option<ProcessInfo>,
    pub(super) max_variety: u32,
    pub(super) max_stack: u32,
    pub(super) rate: u32,
}

impl AutomationInfo {
    // UI roles are stable even for machines with only an output inventory.
    fn inventory_roles(&self) -> &'static [u16] {
        match &self.process {
            None => &[INPUT],
            Some(recipe) if recipe.take.is_empty() => &[OUTPUT],
            Some(_) => &[INPUT, PROCESSING, OUTPUT],
        }
    }

    fn inventory(&self, flow: &Dataflow, id: BlockId, role: u16) -> Option<InventoryId> {
        let slot = self.inventory_roles().iter().position(|&r| r == role)?;
        flow.get_block_inventory(id, slot as u16)
    }

    fn accepts_item(&self, item_id: u16) -> bool {
        self.process
            .as_ref()
            .is_none_or(|recipe| recipe.take.iter().any(|item| item.archetype_id == item_id))
    }

    pub(super) fn is_valid(&self, size: IVec2) -> bool {
        if self.belt
            && (size != IVec2::ONE || !self.input || !self.output || self.process.is_some())
        {
            return false;
        }
        if self.rate == 0 || self.max_stack == 0 || self.max_variety == 0 {
            return false;
        }
        let Some(recipe) = &self.process else {
            return true;
        };
        recipe.take.len() + recipe.give.len() <= self.max_variety as usize
            && recipe
                .take
                .iter()
                .chain(&recipe.give)
                .all(|item| item.amount <= self.max_stack)
    }
}

// resource

#[derive(Default)]
struct AutomationState {
    last_sent: i64,
    elapsed: u32,
    stop_requested: bool,
}

pub(super) struct AutomationResource {
    pub(super) craft_limit: u32,
    pub(super) ticks_per_cell: u32,
    pub(super) catalog: Vec<(u16, String)>,
    pub(super) definitions: AHashMap<u16, AutomationInfo>,
    states: AHashMap<BlockId, AutomationState>,
    item_priorities: Vec<usize>,
    pub(super) recipes: Vec<ProcessInfo>,
    net: LogisticsState,
}

impl Resource for AutomationResource {}

impl AutomationResource {
    pub(super) fn new(
        catalog: Vec<(u16, String)>,
        definitions: AHashMap<u16, AutomationInfo>,
        item_priorities: Vec<usize>,
        recipes: Vec<ProcessInfo>,
    ) -> Self {
        Self {
            craft_limit: 100,
            ticks_per_cell: 4,
            catalog,
            definitions,
            item_priorities,
            recipes,
            net: LogisticsState::default(),
            states: AHashMap::new(),
        }
    }
}

// event handler

pub(super) struct AutomationEventHandler;

impl EventHandler<BlockId> for AutomationEventHandler {
    fn on_insert(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        let ids = [info.inventory_archetype_id; 3];
        flow.insert_inventories(
            InventoryOwner::Block(id),
            &ids[..info.inventory_roles().len()],
        )
        .unwrap();
        resource.states.insert(id, AutomationState::default());
    }

    fn on_remove(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        cell.borrow_mut().unwrap().states.remove(&id);
    }
}

pub(crate) fn catalog(flow: &Dataflow) -> VarDictionary {
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    let resource = cell.borrow().unwrap();

    let mut result = VarDictionary::new();
    for (id, name) in &resource.catalog {
        let info = &resource.definitions[id];
        let size = flow.get_block_archetype(*id).unwrap().size;

        result.set(
            *id,
            &vdict! {
                "title" => name.as_str(),"role"=>info.role.as_str(), "belt" => info.belt, "input" => info.input, "output" => info.output,
                "size" => Vector2i::new(size.x, size.y), "item_id" => info.item_id,
            },
        );
    }
    result
}

pub(crate) fn can_place(flow: &Dataflow, kind: u16, coord: IVec2) -> bool {
    placement_item(flow, kind, coord).is_ok()
}

fn placement_item(
    flow: &Dataflow,
    kind: u16,
    coord: IVec2,
) -> Result<(InventoryId, ItemStack), CommandError> {
    let block = flow
        .get_block_archetype(kind)
        .map_err(|_| "設備ではありません")?;
    let cell = flow
        .find_resources::<AutomationResource>()
        .map_err(|_| "設備ではありません")?;
    let resource = cell.borrow().map_err(|_| "設備ではありません")?;
    let info = resource
        .definitions
        .get(&kind)
        .ok_or("設備ではありません")?;
    if info.belt {
        return Err("配管の両端を選択してください".into());
    }
    if matches!(info.role.as_str(), "inlet" | "storage") && !connected(flow, &resource, coord, None)
    {
        return Err("倉庫に接続してください".into());
    }
    if flow
        .find_block_with_rect(block.rect(coord))
        .next()
        .is_some()
        || block.collision_rect(coord).is_some_and(|area| {
            flow.find_entity_with_collision_rect(area).any(|id| {
                flow.get_entity(*id)
                    .ok()
                    .and_then(|entity| {
                        flow.get_entity_archetype(entity.archetype_id)
                            .ok()?
                            .collision_rect(entity.coord)
                    })
                    .is_some_and(|body| {
                        area.min.cmplt(body.max).all() && body.min.cmplt(area.max).all()
                    })
            })
        })
    {
        return Err("ここには配置できません".into());
    }
    let bag = crate::addon::inventory::global(flow).ok_or("共有在庫がありません")?;
    if flow.get_item_amount(bag, info.item_id).unwrap_or(0) == 0 {
        return Err(CommandError::MissingItems("設備を所持していません"));
    }
    Ok((
        bag,
        ItemStack {
            archetype_id: info.item_id,
            amount: 1,
        },
    ))
}

pub(crate) fn place(flow: &mut Dataflow, kind: u16, coord: IVec2) -> Outcome {
    let (bag, item) = placement_item(flow, kind, coord)?;
    flow.remove_item(bag, item)
        .map_err(|_| "設備を所持していません")?;
    let Ok(_) = flow.insert_block(Block {
        coord,
        archetype_id: kind,
        ..Default::default()
    }) else {
        flow.insert_item(bag, item)
            .expect("restore equipment after failed placement");
        return Err("配置できません".into());
    };
    Ok(())
}

pub(crate) fn find_equipment(flow: &Dataflow, coord: IVec2) -> Result<BlockId, &'static str> {
    let id = *flow
        .find_block_with_point(coord)
        .ok_or("設備がありません")?;
    flow.find_resources::<AutomationResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .states
        .contains_key(&id)
        .then_some(id)
        .ok_or("設備ではありません")
}

pub(crate) fn remove(flow: &mut Dataflow, coord: IVec2) -> Outcome {
    let id = find_equipment(flow, coord).map_err(CommandError::NotFound)?;
    let cell = flow
        .find_resources::<AutomationResource>()
        .map_err(|_| "設備がありません")?;
    let block = flow.get_block(id).map_err(|_| "設備がありません")?;
    let size = flow
        .get_block_archetype(block.archetype_id)
        .map_err(|_| "設備がありません")?
        .size;
    let center = block.coord.as_vec2() + size.as_vec2() * 0.5;
    let r = cell.borrow().map_err(|_| "設備を撤去できません")?;
    let info = &r.definitions[&block.archetype_id];
    let mut items = vec![ItemStack {
        archetype_id: info.item_id,
        amount: 1,
    }];
    for &role in info.inventory_roles() {
        let inventory_id = info.inventory(flow, id, role).ok_or("在庫がありません")?;
        items.extend_from_slice(
            &flow
                .get_inventory(inventory_id)
                .map_err(|_| "在庫を読み込めません")?
                .stacks,
        );
    }

    for &other in r.states.keys().filter(|&&x| x != id) {
        if matches!(role(flow, &r, other), "storage" | "inlet")
            && !connected(flow, &r, flow.get_block(other).unwrap().coord, Some(id))
        {
            return Err("倉庫が分断されます".into());
        }
    }
    for edge in r.net.edges.iter().filter(|e| e.from == id || e.to == id) {
        items.extend(edge.refund());
    }
    drop(r);
    // Reserve every drop before deleting the block and its inventories.
    let mut drops = Vec::with_capacity(items.len());
    let result = (|| {
        for item in items {
            let drop_coord = if drops.is_empty() {
                center
            } else {
                let angle = (drops.len() % 8) as f32 * std::f32::consts::FRAC_PI_4;
                center + Vec2::from_angle(angle) * 0.24
            };
            drops.push(
                ItemEntitySystem::spawn(flow, drop_coord, item)
                    .map_err(|_| "アイテムを生成できません")?,
            );
        }
        flow.remove_block(id).map_err(|_| "設備を撤去できません")?;
        Ok(())
    })();
    if result.is_err() {
        for &drop in &drops {
            flow.remove_entity(drop)
                .expect("discard drop for equipment that was not removed");
        }
    }
    if result.is_ok() {
        cell.borrow_mut()
            .unwrap()
            .net
            .edges
            .retain(|e| e.from != id && e.to != id);
        for drop in drops {
            super::item_entity::recover(flow, drop);
        }
    }
    result
}

pub(crate) fn enable(flow: &mut Dataflow, coord: IVec2, enabled: bool) -> Outcome {
    let id = find_equipment(flow, coord).map_err(CommandError::NotFound)?;
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    let mut resource = cell.borrow_mut().unwrap();
    let state = resource.states.get_mut(&id).unwrap();
    state.stop_requested = !enabled;
    Ok(())
}

pub(super) fn available(f: &Dataflow, r: &AutomationResource, kind: u16) -> bool {
    r.states.iter().any(|(id, s)| {
        !s.stop_requested
            && s.elapsed == 0
            && f.get_block(*id).is_ok_and(|b| b.archetype_id == kind)
    })
}
fn equipment_status(
    flow: &Dataflow,
    id: BlockId,
    info: &AutomationInfo,
    state: &AutomationState,
) -> &'static str {
    let ticks = info.process.as_ref().map_or(0, |p| p.ticks);
    let enabled = !state.stop_requested;
    if !enabled && state.elapsed == 0 {
        "停止中"
    } else if ticks > 0 && state.elapsed == ticks {
        "出力満杯"
    } else if !enabled {
        "加工後に停止"
    } else if state.elapsed > 0 {
        "加工中"
    } else if info.process.as_ref().is_some_and(|recipe| {
        recipe.take.iter().any(|item| {
            let input = info.inventory(flow, id, INPUT).unwrap();
            flow.get_item_amount(input, item.archetype_id).unwrap() < item.amount
        })
    }) {
        "材料不足"
    } else {
        "稼働中"
    }
}

pub(crate) fn equipment_states(f: &Dataflow) -> Vec<(IVec2, u16, &'static str)> {
    let cell = f.find_resources::<AutomationResource>().unwrap();
    let r = cell.borrow().unwrap();
    let mut ids: Vec<_> = r.states.keys().copied().collect();
    ids.sort_unstable();
    ids.into_iter()
        .map(|id| {
            let b = f.get_block(id).unwrap();
            let kind = b.archetype_id;
            (
                b.coord,
                kind,
                equipment_status(f, id, &r.definitions[&kind], &r.states[&id]),
            )
        })
        .collect()
}
pub(crate) fn inspect(flow: &Dataflow, coord: IVec2) -> VarDictionary {
    let Ok(id) = find_equipment(flow, coord) else {
        return Default::default();
    };
    let kind = flow.get_block(id).unwrap().archetype_id;
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    let resource = cell.borrow().unwrap();
    let state = &resource.states[&id];
    let info = &resource.definitions[&kind];
    let ticks = info.process.as_ref().map_or(0, |p| p.ticks);
    let enabled = !state.stop_requested;
    let status = equipment_status(flow, id, info, state);
    let mut slots = VarDictionary::new();
    for &slot in info.inventory_roles() {
        if let Some(inventory_id) = info.inventory(flow, id, slot) {
            slots.set(slot, &inventory::items(flow, inventory_id));
        }
    }
    vdict! {"kind"=>kind,"enabled"=>enabled,"status"=>status,"elapsed"=>state.elapsed,"ticks"=>ticks,"slots"=>&slots}
}

pub(crate) fn transfer(
    flow: &mut Dataflow,
    coord: IVec2,
    slot: u16,
    item_id: u16,
    amount: u32,
    deposit: bool,
) -> Result<u32, inventory::TransferError> {
    let id = find_equipment(flow, coord)?;
    let bag = crate::addon::inventory::global(flow).ok_or("共有在庫がありません")?;
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    if matches!(
        role(flow, &cell.borrow().unwrap(), id),
        "warehouse" | "inlet" | "storage"
    ) {
        return Err("拠点管理端末から設定してください".into());
    }
    let kind = flow.get_block(id).unwrap().archetype_id;
    let inventory_id = cell.borrow().unwrap().definitions[&kind]
        .inventory(flow, id, slot)
        .ok_or("在庫がありません")?;
    if slot == PROCESSING || (deposit && slot != INPUT) {
        return Err("移動できません".into());
    }
    if deposit {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let resource = cell.borrow().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        if !info.accepts_item(item_id) {
            return Err("材料が違います".into());
        }
    }
    inventory::transfer(flow, bag, inventory_id, item_id, amount, deposit)
}

// system

pub struct AutomationSystem;

impl AutomationSystem {
    pub fn process(flow: &mut Dataflow, ticks: u64) -> Result<(), DataflowError> {
        if ticks == 0 {
            return Ok(());
        }
        let cell = flow.find_resources::<AutomationResource>()?;
        let mut resource = cell.borrow_mut()?;

        // Positions and ownership cannot change during the catch-up loop.
        struct Machine {
            coord: IVec2,
            id: BlockId,
            kind: u16,
            input: Option<InventoryId>,
            processing: Option<InventoryId>,
            output: InventoryId,
        }
        let mut order = Vec::with_capacity(resource.states.len());
        for (&id, state) in &resource.states {
            if state.stop_requested && state.elapsed == 0 {
                continue;
            }
            let block = flow.get_block(id)?;
            let info = &resource.definitions[&block.archetype_id];
            let input = info.inventory(flow, id, INPUT);
            let output = if info.process.is_some() {
                info.inventory(flow, id, OUTPUT)
            } else {
                input
            };
            if let Some(output) = output {
                order.push(Machine {
                    coord: block.coord,
                    id,
                    kind: block.archetype_id,
                    input,
                    output,
                    processing: info.inventory(flow, id, PROCESSING),
                });
            }
        }
        order.sort_unstable_by_key(|machine| (machine.coord.x, machine.coord.y));
        for _ in 0..ticks {
            let AutomationResource {
                definitions,
                states,
                ..
            } = &mut *resource;
            'machine: for &Machine {
                id,
                kind,
                input,
                processing,
                output,
                ..
            } in &order
            {
                let Some(recipe) = &definitions[&kind].process else {
                    continue;
                };
                let state = states.get_mut(&id).unwrap();
                if state.stop_requested && state.elapsed == 0 {
                    continue;
                }
                if state.elapsed == 0 && !recipe.take.is_empty() {
                    let source = input.unwrap();
                    let destination = processing.unwrap();
                    // Processing is empty between jobs. Check every input before moving any.
                    let inventory = flow.get_inventory(destination)?;
                    let limits = flow.get_inventory_archetype(inventory.archetype_id)?;
                    if !inventory.stacks.is_empty()
                        || recipe.take.len() > limits.max_variety as usize
                    {
                        continue;
                    }
                    for item in &recipe.take {
                        if flow.get_item_amount(source, item.archetype_id)? < item.amount
                            || flow.get_item_capacity(destination, item.archetype_id)? < item.amount
                        {
                            continue 'machine;
                        }
                    }
                    for &item in &recipe.take {
                        flow.transfer_item(source, destination, item)?;
                    }
                }
                if state.elapsed < recipe.ticks {
                    state.elapsed += 1;
                    if state.elapsed < recipe.ticks {
                        continue;
                    }
                }

                // Recipe IDs are unique. Each missing output needs one free slot.
                let inventory = flow.get_inventory(output)?;
                let limits = flow.get_inventory_archetype(inventory.archetype_id)?;
                let mut variety = inventory.stacks.len();
                for item in &recipe.give {
                    let capacity = flow.get_item_capacity(output, item.archetype_id)?;
                    if capacity < item.amount {
                        continue 'machine;
                    }
                    if capacity == limits.max_stack {
                        variety += 1;
                    }
                }
                if variety > limits.max_variety as usize {
                    continue;
                }
                for item in &recipe.take {
                    if flow.get_item_amount(processing.unwrap(), item.archetype_id)? < item.amount {
                        continue 'machine;
                    }
                }
                for &item in &recipe.take {
                    flow.remove_item(processing.unwrap(), item)?;
                }
                for &item in &recipe.give {
                    flow.insert_item(output, item)?;
                }
                state.elapsed = 0;
            }

            transport(flow, &mut resource);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon::movement::limit_movement;
    use crate::addon::{
        PlayerEventHandler, PlayerResource, PlayerSettings,
        item_entity::{DropSettings, ItemEntityEventHandler, ItemEntityResource},
    };
    use native_core::dataflow::Entity;
    use native_core::dataflow::{
        BlockFieldInfo, BlockInfo, DataflowInfo, EntityFieldInfo, EntityInfo, EventHandlers,
        ItemInfo, ItemStorageInfo, TileFieldInfo,
    };
    use native_core::{self as core, Vec2};
    use std::rc::Rc;

    fn world(size: IVec2, configure: impl FnOnce(&mut AutomationResource)) -> Dataflow {
        let (blocks, items, mut resource, inventories) =
            crate::addon::content::automation_test_content();
        configure(&mut resource);
        let equipment = resource
            .catalog
            .iter()
            .map(|(id, _)| ItemStack {
                archetype_id: resource.definitions[id].item_id,
                amount: 1,
            })
            .collect::<Vec<_>>();
        let mut flow = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            entity_field: EntityFieldInfo {
                entities: vec![
                    EntityInfo {
                        display_name: String::new(),
                        description: String::new(),
                        hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                        collision_rect: Some(core::Rect2::new(
                            Vec2::splat(-0.25),
                            Vec2::splat(0.25),
                        )),
                        y_sorting: false,
                    },
                    EntityInfo {
                        display_name: String::new(),
                        description: String::new(),
                        hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                        collision_rect: None,
                        y_sorting: false,
                    },
                ],
            },
            block_field: BlockFieldInfo {
                blocks: blocks
                    .iter()
                    .enumerate()
                    .map(|(index, name)| BlockInfo {
                        display_name: name.to_string(),
                        description: String::new(),
                        size,
                        hint_rect: core::Rect2::new(Vec2::splat(-4.0), Vec2::splat(4.0)),
                        collision_rect: (index != 1)
                            .then(|| core::Rect2::new(Vec2::ZERO, size.as_vec2())),
                        y_sorting: false,
                    })
                    .collect(),
            },
            item_storage: ItemStorageInfo {
                inventories,
                items: items
                    .into_iter()
                    .map(|name| ItemInfo {
                        kind: native_core::dataflow::ItemKind::Solid,
                        display_name: name,
                        description: String::new(),
                    })
                    .collect(),
            },
            event_handlers: EventHandlers {
                tiles: vec![],
                entities: vec![Rc::new(PlayerEventHandler), Rc::new(ItemEntityEventHandler)],
                blocks: blocks
                    .iter()
                    .map(|_| Rc::new(AutomationEventHandler) as Rc<dyn EventHandler<BlockId>>)
                    .collect(),
            },
        });
        flow.insert_resources(resource).unwrap();
        flow.insert_resources(PlayerResource::new(PlayerSettings {
            spawn: [0.0, 3.0],
            speed: 2.0,
        }))
        .unwrap();
        flow.insert_resources(crate::addon::inventory::InventoryResource::new(vec![]))
            .unwrap();
        flow.insert_resources(ItemEntityResource::new(
            1,
            DropSettings {
                attraction_radius: 2.0,
                attraction_speed: 10.0,
                pickup_radius: 0.5,
            },
        ))
        .unwrap();
        let _player = flow
            .insert_entity(Entity {
                coord: Vec2::new(0.0, 3.0),
                ..Default::default()
            })
            .unwrap();
        let bag = flow
            .insert_inventories(InventoryOwner::Global, &[0])
            .unwrap()[0];
        for item in equipment {
            flow.insert_item(bag, item).unwrap();
        }
        flow
    }

    fn equipment_item(flow: &Dataflow, kind: u16) -> u16 {
        flow.find_resources::<AutomationResource>()
            .unwrap()
            .borrow()
            .unwrap()
            .definitions[&kind]
            .item_id
    }

    fn place(flow: &mut Dataflow, kind: u16, x: i32) -> BlockId {
        flow.insert_block(Block {
            coord: IVec2::new(x, 0),
            archetype_id: kind,
            ..Default::default()
        })
        .unwrap()
    }

    fn item(archetype_id: u16, amount: u32) -> ItemStack {
        ItemStack {
            archetype_id,
            amount,
        }
    }

    fn count(flow: &Dataflow, id: BlockId, kind: u16) -> u32 {
        flow.get_item_amount(flow.get_block_inventory(id, INPUT).unwrap(), kind)
            .unwrap()
    }

    fn run(flow: &mut Dataflow, ticks: u64) {
        AutomationSystem::process(flow, ticks).unwrap();
    }

    #[test]
    fn explicit_edges() {
        for step in [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y] {
            let mut f = world(IVec2::ONE, |_| {});
            let miner = place(&mut f, 0, 0);
            let chest = f
                .insert_block(Block {
                    archetype_id: 3,
                    coord: step,
                    ..Default::default()
                })
                .unwrap();
            run(&mut f, 24);
            assert_eq!(count(&f, chest, 0), 0);
            link(&mut f, vec![IVec2::ZERO, step]).unwrap();
            assert!(link(&mut f, vec![IVec2::ZERO, step]).is_err());
            run(&mut f, 12);
            assert_eq!(count(&f, chest, 0), 1);
            assert_eq!(
                f.get_item_amount(f.get_block_inventory(miner, 0).unwrap(), 0)
                    .unwrap(),
                0
            );
        }
    }

    #[test]
    fn warehouse_network_and_capacity() {
        let mut f = world(IVec2::ONE, |_| {});
        let base = crate::addon::inventory::global(&f).unwrap();
        assert!(super::place(&mut f, 6, IVec2::X).is_err());
        super::place(&mut f, 4, IVec2::ZERO).unwrap();
        super::place(&mut f, 5, IVec2::X).unwrap();
        super::place(&mut f, 6, IVec2::X * 2).unwrap();
        assert_eq!(
            f.get_inventory_archetype(f.get_inventory(base).unwrap().archetype_id)
                .unwrap()
                .max_stack,
            64
        );
        assert!(remove(&mut f, IVec2::X).is_err());
        remove(&mut f, IVec2::X * 2).unwrap();
        assert!(f.insert_item(base, item(0, 65)).is_err());
        remove(&mut f, IVec2::X).unwrap();
    }

    #[test]
    fn slow_production_rotates_outputs() {
        let mut f = world(IVec2::ONE, |_| {});
        let base = crate::addon::inventory::global(&f).unwrap();
        let belt = equipment_item(&f, 1);
        f.insert_item(base, item(belt, 1)).unwrap();
        place(&mut f, 0, 0);
        let a = place(&mut f, 3, -1);
        let b = place(&mut f, 3, 1);
        for x in [-1, 1] {
            link(&mut f, vec![IVec2::ZERO, IVec2::X * x]).unwrap();
        }
        run(&mut f, 100);
        assert_eq!((count(&f, a, 0), count(&f, b, 0)), (2, 2));
    }

    #[test]
    fn merge_backpressure_and_recovery() {
        let mut f = world(IVec2::ONE, |_| {});
        let base = crate::addon::inventory::global(&f).unwrap();
        let belt = equipment_item(&f, 1);
        f.insert_item(base, item(belt, 1)).unwrap();
        let chest = place(&mut f, 3, 0);
        let dest = f.get_block_inventory(chest, INPUT).unwrap();
        f.insert_item(dest, item(0, 255)).unwrap();
        for x in [-1, 1] {
            place(&mut f, 0, x);
            link(&mut f, vec![IVec2::X * x, IVec2::ZERO]).unwrap();
        }
        run(&mut f, 30);
        assert_eq!(count(&f, chest, 0), 256);
        unlink(&mut f, 1).unwrap();
        unlink(&mut f, 2).unwrap();
        assert_eq!(f.get_item_amount(base, 0).unwrap(), 1);
        assert_eq!(f.get_item_amount(base, belt).unwrap(), 2);
    }

    #[test]
    fn crafting_inventory_and_machine_constraints() {
        use crate::addon::crafting::{Failure, craft, plan};
        let mut f = world(IVec2::ONE, |_| {});
        let base = inventory::global(&f).unwrap();
        place(&mut f, 7, 0);
        let furnace = place(&mut f, 2, 1);
        f.insert_item(base, item(0, 6)).unwrap();
        f.insert_item(base, item(1, 1)).unwrap();
        let preview = plan(&f, 2);
        assert_eq!(preview.consumed, vec![item(0, 2), item(1, 1)]);
        let gear = preview.produced[0].archetype_id;
        f.insert_item(base, item(gear, 64)).unwrap();
        let version = f.get_inventory(base).unwrap().version;
        assert_eq!(craft(&mut f, 2), Err(Failure::Full));
        assert_eq!(f.get_inventory(base).unwrap().version, version);
        assert_eq!(f.get_item_amount(base, 0).unwrap(), 6);
        f.remove_item(base, item(gear, 64)).unwrap();
        let input = f.get_block_inventory(furnace, INPUT).unwrap();
        f.insert_item(input, item(0, 2)).unwrap();
        run(&mut f, 1);
        assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
        f.insert_item(base, item(1, 1)).unwrap();
        craft(&mut f, 2).unwrap();
        let spare = equipment_item(&f, 2);
        f.insert_item(base, item(spare, 1)).unwrap();
        place(&mut f, 2, 2);
        craft(&mut f, 2).unwrap();
        assert_eq!(f.get_item_amount(base, gear).unwrap(), 2);
    }

    #[test]
    fn recursive_cycle_and_surplus() {
        use crate::addon::crafting::{Failure, craft};
        let mut f = world(IVec2::ONE, |r| {
            r.recipes[1].take = r.recipes[2].give.clone();
        });
        place(&mut f, 7, 0);
        place(&mut f, 2, 1);
        assert_eq!(craft(&mut f, 2), Err(Failure::Cycle));
        let mut f = world(IVec2::ONE, |r| r.recipes[1].give[0].amount = 3);
        let base = inventory::global(&f).unwrap();
        place(&mut f, 7, 0);
        place(&mut f, 2, 1);
        f.insert_item(base, item(0, 2)).unwrap();
        craft(&mut f, 2).unwrap();
        assert_eq!(f.get_item_amount(base, 1).unwrap(), 1);
    }

    #[test]
    fn instant_craft() {
        use crate::addon::crafting::{Failure, craft, plan};
        let mut f = world(IVec2::ONE, |_| {});
        let base = inventory::global(&f).unwrap();
        f.insert_item(base, item(0, 8)).unwrap();
        assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
        place(&mut f, 7, 0);
        place(&mut f, 2, 1);
        assert_eq!(craft(&mut f, 4), Err(Failure::Score));
        enable(&mut f, IVec2::X, false).unwrap();
        assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
        enable(&mut f, IVec2::X, true).unwrap();
        let v = f.get_inventory(base).unwrap().version;
        let preview = plan(&f, 2);
        assert_eq!(preview.score, 35);
        assert_eq!(preview.consumed, vec![item(0, 4)]);
        craft(&mut f, 2).unwrap();
        assert_eq!(f.get_inventory(base).unwrap().version, v + 1);
        assert_eq!(
            f.get_item_amount(base, preview.produced[0].archetype_id)
                .unwrap(),
            1
        );
        craft(&mut f, 2).unwrap();
        assert_eq!(craft(&mut f, 2), Err(Failure::Missing));
        assert_eq!(f.get_inventory(base).unwrap().version, v + 2);
    }
    #[test]
    fn completed_line_requires_real_stock() {
        let mut f = world(IVec2::ONE, |_| {});
        let base = crate::addon::inventory::global(&f).unwrap();
        let belt = equipment_item(&f, 1);
        f.insert_item(base, item(belt, 1)).unwrap();
        for (x, kind) in [0, 2, 6, 4, 7].into_iter().enumerate() {
            place(&mut f, kind, x as i32);
        }
        link(&mut f, vec![IVec2::X, IVec2::X * 2]).unwrap();
        use crate::addon::crafting::{Failure, craft};
        assert!(craft(&mut f, 4).is_err());
        link(&mut f, vec![IVec2::ZERO, IVec2::X]).unwrap();
        assert_eq!(craft(&mut f, 1), Err(Failure::Auto));
        enable(&mut f, IVec2::ZERO, false).unwrap();
        assert_eq!(craft(&mut f, 1), Err(Failure::Missing));
        enable(&mut f, IVec2::ZERO, true).unwrap();
        assert_eq!(craft(&mut f, 4), Err(Failure::Missing));
        let miner = equipment_item(&f, 0);
        run(&mut f, 100);
        assert_eq!(f.get_item_amount(base, miner).unwrap(), 1);
        run(&mut f, 400);
        craft(&mut f, 4).unwrap();
        assert_eq!(f.get_item_amount(base, miner).unwrap(), 2);
    }

    #[test]
    fn reject_invalid_definitions() {
        let flow = world(IVec2::ONE, |_| {});
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = resource.definitions.get_mut(&2).unwrap();
        info.rate = 0;
        assert!(!info.is_valid(IVec2::ONE));
        info.rate = 1;
        info.max_variety = 1;
        assert!(!info.is_valid(IVec2::ONE));
        info.max_variety = 2;
        assert!(info.is_valid(IVec2::ONE));
    }

    #[test]
    fn processing_waits_for_output() {
        let mut flow = world(IVec2::ONE, |_| {});
        let id = place(&mut flow, 2, 0);
        let chest = place(&mut flow, 3, 1);
        let [input, processing, output] =
            [INPUT, PROCESSING, OUTPUT].map(|slot| flow.get_block_inventory(id, slot).unwrap());
        flow.insert_item(input, item(0, 4)).unwrap();
        run(&mut flow, 1);
        assert_eq!(flow.get_item_amount(input, 0).unwrap(), 2);
        assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
        flow.remove_item(input, item(0, 2)).unwrap();
        run(&mut flow, 46);
        assert_eq!(count(&flow, chest, 1), 0);
        assert_eq!(count(&flow, chest, 0), 0);
        enable(&mut flow, IVec2::X, false).unwrap();
        flow.insert_item(output, item(1, 64)).unwrap();
        run(&mut flow, 3);
        assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
        flow.remove_item(output, item(1, 1)).unwrap();
        run(&mut flow, 1);
        assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 0);
        assert_eq!(flow.get_item_amount(output, 1).unwrap(), 64);
        flow.remove_item(output, item(1, 64)).unwrap();
        remove(&mut flow, IVec2::ZERO).unwrap();
        assert_eq!(place(&mut flow, 0, 0), id);
        run(&mut flow, 24);
        let output = flow.get_block_inventory(id, 0).unwrap();
        assert!(flow.get_block_inventory(id, 1).is_none());
        assert_eq!(flow.get_item_amount(output, 0).unwrap(), 1);
        flow.remove_item(output, item(0, 1)).unwrap();
        remove(&mut flow, IVec2::ZERO).unwrap();
    }

    #[test]
    fn missing_material_leaves_input_intact() {
        let mut flow = world(IVec2::ONE, |resource| {
            let info = resource.definitions.get_mut(&2).unwrap();
            info.process.as_mut().unwrap().take.push(item(2, 1));
            assert!(info.is_valid(IVec2::ONE));
        });
        let id = place(&mut flow, 2, 0);
        let input = flow.get_block_inventory(id, INPUT).unwrap();
        let processing = flow.get_block_inventory(id, PROCESSING).unwrap();
        flow.insert_item(input, item(0, 2)).unwrap();
        run(&mut flow, 1);
        assert_eq!(flow.get_item_amount(input, 0).unwrap(), 2);
        assert!(flow.get_inventory(processing).unwrap().stacks.is_empty());
        flow.insert_item(input, item(2, 1)).unwrap();
        run(&mut flow, 1);
        assert!(flow.get_inventory(input).unwrap().stacks.is_empty());
        assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
        assert_eq!(flow.get_item_amount(processing, 2).unwrap(), 1);

        flow.remove_block(id).unwrap();
        assert!(flow.get_inventory(processing).is_err());
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        assert!(!cell.borrow().unwrap().states.contains_key(&id));
    }

    #[test]
    fn finish_before_stopping() {
        let mut flow = world(IVec2::ONE, |_| {});
        super::place(&mut flow, 0, IVec2::ZERO).unwrap();
        assert!(super::place(&mut flow, 1, IVec2::ZERO).is_err());
        AutomationSystem::process(&mut flow, 1).unwrap();
        enable(&mut flow, IVec2::ZERO, false).unwrap();
        AutomationSystem::process(&mut flow, 100).unwrap();
        let inventory_id = flow
            .get_block_inventory(find_equipment(&flow, IVec2::ZERO).unwrap(), 0)
            .unwrap();
        assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 1);
        enable(&mut flow, IVec2::ZERO, true).unwrap();
        AutomationSystem::process(&mut flow, 24).unwrap();
        assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 2);
    }

    #[test]
    fn placement_consumes_stock_and_checks_collision() {
        let mut flow = world(IVec2::ONE, |_| {});
        let bag = crate::addon::inventory::global(&flow).unwrap();
        let miner = equipment_item(&flow, 0);
        let belt = equipment_item(&flow, 1);
        let player_cell = IVec2::new(0, 3);
        assert!(!can_place(&flow, 0, player_cell));
        assert!(super::place(&mut flow, 0, player_cell).is_err());
        assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);

        assert!(super::place(&mut flow, 1, player_cell).is_err());
        assert_eq!(flow.get_item_amount(bag, belt).unwrap(), 1);
        assert!(super::place(&mut flow, 1, IVec2::ZERO).is_err());

        super::place(&mut flow, 0, IVec2::ZERO).unwrap();
        assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
        remove(&mut flow, IVec2::ZERO).unwrap();
        let player = PlayerSystem::current(&flow).unwrap();
        flow.move_entity(player, Vec2::splat(0.5)).unwrap();
        ItemEntitySystem::process(&mut flow, 0.1);
        assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);
        super::place(&mut flow, 0, IVec2::X).unwrap();
        assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
    }

    #[test]
    fn solid_equipment_stops_fast_movement_and_belts_allow_crossing() {
        let mut flow = world(IVec2::ONE, |_| {});
        place(&mut flow, 0, 2);
        place(&mut flow, 1, 1);
        let mut player = flow
            .get_entity(PlayerSystem::current(&flow).unwrap())
            .unwrap()
            .clone();
        player.coord = Vec2::splat(0.5);
        assert_eq!(
            limit_movement(&flow, &player, Vec2::new(1.5, 0.5)),
            Vec2::new(1.5, 0.5)
        );
        assert_eq!(
            limit_movement(&flow, &player, Vec2::new(4.0, 0.5)),
            Vec2::new(1.75, 0.5)
        );
        player.coord = Vec2::new(1.75, 0.5);
        assert_eq!(
            limit_movement(&flow, &player, Vec2::new(3.0, 1.5)),
            Vec2::new(1.75, 1.5)
        );
    }

    #[test]
    fn dismantling_preserves_raw_materials_and_supports_partial_pickup() {
        let mut flow = world(IVec2::ONE, |_| {});
        let furnace = place(&mut flow, 2, 0);
        let chest = place(&mut flow, 3, 5);
        let [input, processing, output] = [INPUT, PROCESSING, OUTPUT]
            .map(|slot| flow.get_block_inventory(furnace, slot).unwrap());
        flow.insert_item(input, item(0, 5)).unwrap();
        flow.insert_item(output, item(1, 6)).unwrap();
        run(&mut flow, 1);
        assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);

        let drops = flow.find_resources::<ItemEntityResource>().unwrap();
        let held = drops.borrow_mut().unwrap();
        assert!(remove(&mut flow, IVec2::ZERO).is_err());
        assert_eq!(flow.get_item_amount(input, 0).unwrap(), 3);
        assert!(held.drops.is_empty());
        drop(held);
        remove(&mut flow, IVec2::ZERO).unwrap();
        assert!(flow.get_block(furnace).is_err());
        let furnace_item = equipment_item(&flow, 2);
        let bag = crate::addon::inventory::global(&flow).unwrap();
        assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 5);
        assert_eq!(flow.get_item_amount(bag, 1).unwrap(), 6);
        assert_eq!(flow.get_item_amount(bag, furnace_item).unwrap(), 2);
        let chest_input = flow.get_block_inventory(chest, INPUT).unwrap();
        flow.insert_item(chest_input, item(0, 200)).unwrap();
        remove(&mut flow, IVec2::new(5, 0)).unwrap();
        let player = PlayerSystem::current(&flow).unwrap();
        let bag = crate::addon::inventory::global(&flow).unwrap();
        flow.move_entity(player, Vec2::new(5.5, 0.5)).unwrap();
        ItemEntitySystem::process(&mut flow, 0.1);
        assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 64);
        assert!(
            drops
                .borrow()
                .unwrap()
                .drops
                .values()
                .any(|stack| *stack == item(0, 141))
        );
    }
}
