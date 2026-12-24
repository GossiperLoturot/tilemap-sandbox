pub mod client;
use ahash::AHashMap;
use native_core::dataflow::{
    BlockId, Dataflow, DataflowError, EventHandler, Inventory, InventoryOwner, Item, ItemChange, ItemError, Resource,
};
use native_core::IVec2;

const INPUT: u16 = 0;
const PROCESSING: u16 = 1;
const OUTPUT: u16 = 2;

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::South => Self::North,
            Self::East => Self::West,
            Self::West => Self::East,
        }
    }
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Port {
    pub(super) direction: Direction,
    pub(super) offset: u32,
}

impl Port {
    // Occupied edge cell and the cell across the edge.
    fn cells(self, origin: IVec2, size: IVec2) -> (IVec2, IVec2) {
        let i = i32::try_from(self.offset).expect("validated port offset");
        let (local, step) = match self.direction {
            Direction::North => (IVec2::new(i, 0), -IVec2::Y),
            Direction::South => (IVec2::new(i, size.y - 1), IVec2::Y),
            Direction::West => (IVec2::new(0, i), -IVec2::X),
            Direction::East => (IVec2::new(size.x - 1, i), IVec2::X),
        };
        (origin + local, origin + local + step)
    }
}

// definition

#[derive(Clone)]
pub(super) struct ProcessInfo {
    pub(super) ticks: u32,
    pub(super) take: Vec<Item>,
    pub(super) give: Vec<Item>,
}

pub(super) struct AutomationInfo {
    pub(super) input: Option<Port>,
    pub(super) output: Option<Port>,
    pub(super) process: Option<ProcessInfo>,
    pub(super) max_variety: u32,
    pub(super) max_stack: u32,
    pub(super) rate: u32,
}

impl AutomationInfo {
    pub(super) fn valid(&self, size: IVec2) -> bool {
        if self.rate == 0 || self.max_stack == 0 || self.max_variety == 0 {
            return false;
        }
        for port in [self.input, self.output].into_iter().flatten() {
            let width = match port.direction {
                Direction::North | Direction::South => size.x,
                Direction::East | Direction::West => size.y,
            };
            if port.offset >= width.unsigned_abs() || width <= 0 {
                return false;
            }
        }
        let Some(recipe) = &self.process else { return true };
        let mut kinds = ahash::AHashSet::new();
        recipe.ticks > 0
            && !recipe.give.is_empty()
            && recipe
                .take
                .iter()
                .chain(&recipe.give)
                .all(|item| item.amount > 0 && item.amount <= self.max_stack && kinds.insert(item.archetype_id))
            && u32::try_from(kinds.len()).is_ok_and(|n| n <= self.max_variety)
    }
}

// resource

#[derive(Default)]
struct AutomationState {
    elapsed: u32,
    draining: bool,
}

pub(super) struct AutomationResource {
    pub(super) catalog: Vec<(u16, String)>,
    definitions: AHashMap<u16, AutomationInfo>,
    states: AHashMap<BlockId, AutomationState>,
    names: AHashMap<u16, String>,
}

impl Resource for AutomationResource {}

impl AutomationResource {
    pub(super) fn new(
        catalog: Vec<(u16, String)>,
        definitions: AHashMap<u16, AutomationInfo>,
        names: AHashMap<u16, String>,
    ) -> Self {
        Self { catalog, definitions, names, states: AHashMap::new() }
    }
}

// event handler

pub(super) struct AutomationEventHandler;

impl EventHandler<BlockId> for AutomationEventHandler {
    fn on_insert(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = &resource.definitions[&flow.get_block(id).unwrap().archetype_id];
        let slots: &[u16] = match &info.process {
            None => &[INPUT],
            Some(recipe) if recipe.take.is_empty() => &[OUTPUT],
            Some(_) => &[INPUT, PROCESSING, OUTPUT],
        };
        for &slot in slots {
            flow.insert_inventory(Inventory {
                owner: InventoryOwner::Block(id, slot),
                max_variety: info.max_variety,
                max_stack: info.max_stack,
            }).unwrap();
        }
        resource.states.insert(id, AutomationState::default());
    }

    fn can_remove(&self, flow: &Dataflow, id: BlockId) -> bool {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        let Ok(resource) = cell.borrow() else { return false };
        resource.states[&id].elapsed == 0
            && [INPUT, PROCESSING, OUTPUT].into_iter().all(|slot| {
                flow.get_block_inventory(id, slot).is_none_or(|inv| flow.get_item_page(inv).unwrap().items.is_empty())
            })
    }

    fn on_remove(&self, flow: &mut Dataflow, id: BlockId) {
        let cell = flow.find_resources::<AutomationResource>().unwrap();
        cell.borrow_mut().unwrap().states.remove(&id);
    }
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
        if resource.states.is_empty() {
            return Ok(());
        }
        // Positions and ownership cannot change during the catch-up loop.
        let mut order = Vec::new();
        for (&id, state) in &resource.states {
            if state.draining && state.elapsed == 0 { continue; }
            let block = flow.get_block(id)?;
            let info = &resource.definitions[&block.archetype_id];
            let slot = if info.process.is_some() { OUTPUT } else { INPUT };
            if let Some(inv) = flow.get_block_inventory(id, slot) {
                order.push((block.coord, id, block.archetype_id, inv));
            }
        }
        order.sort_unstable_by_key(|(coord, ..)| (coord.x, coord.y));
        let AutomationResource { definitions, states, names, .. } = &mut *resource;
        let mut changes = Vec::new();
        for _ in 0..ticks {
            for &(_, id, kind, output) in &order {
                let Some(recipe) = &definitions[&kind].process else { continue };
                let state = states.get_mut(&id).unwrap();
                if state.draining && state.elapsed == 0 { continue; }
                let processing = flow.get_block_inventory(id, PROCESSING);
                if state.elapsed == 0 && !recipe.take.is_empty() {
                    let source = flow.get_block_inventory(id, INPUT).unwrap();
                    let destination = processing.unwrap();
                    changes.clear();
                    changes.extend(recipe.take.iter().cloned().map(|item| ItemChange::Transfer {
                        source, destination, item,
                    }));
                    match flow.apply_item_changes(&changes) {
                        Ok(()) => {}
                        Err(DataflowError::ItemError(ItemError::ItemConflict)) => continue,
                        Err(err) => return Err(err),
                    }
                }
                if state.elapsed < recipe.ticks {
                    state.elapsed += 1;
                }
                if state.elapsed < recipe.ticks {
                    continue;
                }

                changes.clear();
                changes.extend(recipe.take.iter().cloned().map(|item| ItemChange::Remove {
                    inventory_id: processing.unwrap(), item,
                }));
                changes.extend(recipe.give.iter().cloned().map(|item| ItemChange::Insert {
                    inventory_id: output, item,
                }));
                match flow.apply_item_changes(&changes) {
                    Ok(()) => state.elapsed = 0,
                    Err(DataflowError::ItemError(ItemError::ItemConflict)) => {}
                    Err(err) => return Err(err),
                }
            }

            // Each matched input edge has exactly one neighbor. Reserve its slots
            // locally; no page is mutated until the entire transport plan is ready.
            changes.clear();
            for &(coord, id, kind, source) in &order {
                if states[&id].draining { continue; }
                let info = &definitions[&kind];
                let Some(output) = info.output else { continue };
                let (_, neighbor) = output.cells(coord, flow.get_block_archetype(kind)?.size);
                let Some(&target) = flow.find_block_with_point(neighbor) else { continue };
                if states.get(&target).is_none_or(|state| state.draining) {
                    continue;
                }
                let block = flow.get_block(target)?;
                let receiver = &definitions[&block.archetype_id];
                let Some(input) = receiver.input else { continue };
                if input.direction != output.direction.opposite()
                    || input.cells(block.coord, flow.get_block_archetype(block.archetype_id)?.size).0 != neighbor
                {
                    continue;
                }
                let Some(destination) = flow.get_block_inventory(target, INPUT) else { continue };
                let mut slots = flow.get_inventory(destination)?.max_variety as usize
                    - flow.get_item_page(destination)?.items.len();
                let mut remaining = info.rate;
                let mut stacks: Vec<_> =
                    flow.get_item_page(source)?.items.iter().filter(|v| names.contains_key(&v.archetype_id)).collect();
                stacks.sort_unstable_by(|a, b| names[&a.archetype_id].cmp(&names[&b.archetype_id]));
                for stack in stacks {
                    let key = stack.archetype_id;
                    if receiver.process.as_ref().is_some_and(|p| !p.take.iter().any(|v| v.archetype_id == key))
                    {
                        continue;
                    }
                    let amount = remaining.min(stack.amount).min(flow.get_item_capacity(destination, key)?);
                    if amount == 0 {
                        continue;
                    }
                    if flow.get_item_amount(destination, key)? == 0 {
                        if slots == 0 {
                            continue;
                        }
                        slots -= 1;
                    }
                    changes.push(ItemChange::Transfer {
                        source,
                        destination,
                        item: Item { archetype_id: key, amount },
                    });
                    remaining -= amount;
                    if remaining == 0 {
                        break;
                    }
                }
            }
            if !changes.is_empty() {
                flow.apply_item_changes(&changes)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_core::{self as core, Vec2};
    use native_core::dataflow::{
        Block, BlockFieldInfo, BlockInfo, DataflowInfo, EntityFieldInfo, EventHandlers, ItemInfo, ItemStorageInfo,
        TileFieldInfo,
    };
    use std::rc::Rc;

    pub(super) fn world(size: IVec2, configure: impl FnOnce(&mut AutomationResource)) -> Dataflow {
        let (blocks, items, mut resource) = crate::addon::content::automation_test_content();
        configure(&mut resource);
        let mut flow = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            entity_field: EntityFieldInfo { entities: vec![] },
            block_field: BlockFieldInfo {
                blocks: blocks
                    .iter()
                    .map(|name| BlockInfo {
                        display_name: name.to_string(),
                        description: String::new(),
                        size,
                        hint_rect: core::Rect2::new(Vec2::splat(-4.0), Vec2::splat(4.0)),
                        collision_rect: None,
                        y_sorting: false,
                    })
                    .collect(),
            },
            item_storage: ItemStorageInfo {
                items: items
                    .into_iter()
                    .map(|name| ItemInfo { display_name: name, description: String::new() })
                    .collect(),
            },
            event_handlers: EventHandlers {
                tiles: vec![],
                entities: vec![],
                blocks: blocks
                    .iter()
                    .map(|_| Rc::new(AutomationEventHandler) as Rc<dyn EventHandler<BlockId>>)
                    .collect(),
            },
        });
        flow.insert_resources(resource).unwrap();
        flow
    }

    fn place(flow: &mut Dataflow, kind: u16, x: i32) -> BlockId {
        flow.insert_block(Block { coord: IVec2::new(x, 0), archetype_id: kind, ..Default::default() }).unwrap()
    }

    fn item(archetype_id: u16, amount: u32) -> Item {
        Item { archetype_id, amount }
    }

    fn count(flow: &Dataflow, id: BlockId, kind: u16) -> u32 {
        flow.get_item_amount(flow.get_block_inventory(id, INPUT).unwrap(), kind).unwrap()
    }

    fn run(flow: &mut Dataflow, ticks: u64) {
        AutomationSystem::process(flow, ticks).unwrap();
    }

    #[test]
    fn production_line() {
        let mut f = world(IVec2::ONE, |_| {});
        let [miner, belt, furnace, chest] = [0, 1, 2, 3].map(|kind| place(&mut f, kind, i32::from(kind)));
        run(&mut f, 23);
        assert_eq!(f.get_item_amount(f.get_block_inventory(miner, OUTPUT).unwrap(), 0).unwrap() + count(&f, belt, 0), 0);
        run(&mut f, 1);
        assert_eq!(count(&f, belt, 0), 1);
        assert_eq!(count(&f, furnace, 0), 0);
        run(&mut f, 1);
        assert_eq!(count(&f, furnace, 0), 1);
        run(&mut f, 24);
        assert_eq!(count(&f, furnace, 0), 2);
        let cell = f.find_resources::<AutomationResource>().unwrap();
        assert_eq!(cell.borrow().unwrap().states[&furnace].elapsed, 0);
        run(&mut f, 1);
        assert_eq!(cell.borrow().unwrap().states[&furnace].elapsed, 1);
        run(&mut f, 46);
        assert_eq!(count(&f, chest, 1), 0);
        run(&mut f, 1);
        assert_eq!(count(&f, chest, 1), 1);
    }

    #[test]
    fn frame_and_placement_order() {
        for frames in [1, 120, 300, 720] {
            let mut f = world(IVec2::ONE, |_| {});
            for kind in [3, 2, 1, 0] {
                place(&mut f, kind, i32::from(kind));
            }
            for _ in 0..frames {
                let before = f.get_tick();
                f.process(5.0 / frames as f32);
                let ticks = f.get_tick() - before;
                run(&mut f, ticks);
            }
            assert_eq!(f.get_tick(), 120);
            assert_eq!(count(&f, 0, 1), 1);
            assert_eq!(count(&f, 2, 0), 1);
        }
    }

    #[test]
    fn reject_invalid_definitions() {
        let f = world(IVec2::ONE, |_| {});
        let cell = f.find_resources::<AutomationResource>().unwrap();
        let mut resource = cell.borrow_mut().unwrap();
        let info = resource.definitions.get_mut(&2).unwrap();
        info.rate = 0;
        assert!(!info.valid(IVec2::ONE));
        info.rate = 1;
        info.input.as_mut().unwrap().offset = 1;
        assert!(!info.valid(IVec2::ONE));
        assert!(info.valid(IVec2::splat(2)));
        info.input.as_mut().unwrap().offset = 0;
        info.max_variety = 1;
        assert!(!info.valid(IVec2::ONE));
        info.max_variety = 2;
        info.process.as_mut().unwrap().ticks = 0;
        assert!(!info.valid(IVec2::ONE));
        info.process.as_mut().unwrap().ticks = 1;
        info.process.as_mut().unwrap().give[0].archetype_id = 0;
        assert!(!info.valid(IVec2::ONE));
    }

    #[test]
    fn processing_waits_for_output_and_protects_inventory() {
        let mut f = world(IVec2::ONE, |_| {});
        let id = place(&mut f, 2, 0);
        let chest = place(&mut f, 3, 1);
        let [input, processing, output] = [INPUT, PROCESSING, OUTPUT]
            .map(|slot| f.get_block_inventory(id, slot).unwrap());
        f.insert_item(input, item(0, 4)).unwrap();
        run(&mut f, 1);
        assert_eq!(f.get_item_amount(input, 0).unwrap(), 2);
        assert_eq!(f.get_item_amount(processing, 0).unwrap(), 2);
        f.remove_item(input, item(0, 2)).unwrap();
        assert!(f.remove_block(id).is_err());
        run(&mut f, 46);
        assert_eq!(count(&f, chest, 1), 0);
        assert_eq!(count(&f, chest, 0), 0);
        client::enable(&mut f, IVec2::X, false).unwrap();
        f.insert_item(output, item(1, 64)).unwrap();
        run(&mut f, 3);
        assert_eq!(f.get_item_amount(processing, 0).unwrap(), 2);
        f.remove_item(output, item(1, 1)).unwrap();
        run(&mut f, 1);
        assert_eq!(f.get_item_amount(processing, 0).unwrap(), 0);
        assert_eq!(f.get_item_amount(output, 1).unwrap(), 64);
        assert!(f.remove_block(id).is_err());
        f.remove_item(output, item(1, 64)).unwrap();
        f.remove_block(id).unwrap();
        assert_eq!(place(&mut f, 0, 0), id);
        run(&mut f, 24);
        let output = f.get_block_inventory(id, OUTPUT).unwrap();
        assert_eq!(f.get_item_amount(output, 0).unwrap(), 1);
        f.remove_item(output, item(0, 1)).unwrap();
        f.remove_block(id).unwrap();
    }

    #[test]
    fn missing_material_leaves_input_intact() {
        let mut f = world(IVec2::ONE, |resource| {
            let info = resource.definitions.get_mut(&2).unwrap();
            info.process.as_mut().unwrap().take.push(item(2, 1));
            assert!(info.valid(IVec2::ONE));
        });
        let id = place(&mut f, 2, 0);
        let input = f.get_block_inventory(id, INPUT).unwrap();
        let processing = f.get_block_inventory(id, PROCESSING).unwrap();
        f.insert_item(input, item(0, 2)).unwrap();
        run(&mut f, 1);
        assert_eq!(f.get_item_amount(input, 0).unwrap(), 2);
        assert!(f.get_item_page(processing).unwrap().items.is_empty());
        assert!(f.remove_block(id).is_err());
        f.insert_item(input, item(2, 1)).unwrap();
        run(&mut f, 1);
        assert!(f.get_item_page(input).unwrap().items.is_empty());
        assert_eq!(f.get_item_amount(processing, 0).unwrap(), 2);
        assert_eq!(f.get_item_amount(processing, 2).unwrap(), 1);
    }

    #[test]
    fn ports_move_across_pages() {
        let mut f = world(IVec2::new(3, 2), |r| {
            r.definitions.get_mut(&0).unwrap().output.as_mut().unwrap().offset = 1;
            r.definitions.get_mut(&3).unwrap().input.as_mut().unwrap().offset = 1;
        });
        let miner = place(&mut f, 0, -3);
        let chest = place(&mut f, 3, 0);
        run(&mut f, 24);
        assert_eq!(count(&f, chest, 0), 1);
        f.move_block(chest, IVec2::new(0, 1)).unwrap();
        run(&mut f, 24);
        assert_eq!(f.get_item_amount(f.get_block_inventory(miner, OUTPUT).unwrap(), 0).unwrap(), 1);
        f.move_block(chest, IVec2::ZERO).unwrap();
        run(&mut f, 1);
        assert_eq!(count(&f, chest, 0), 2);
    }

    #[test]
    fn transport_reserves_last_slot_in_name_order() {
        let mut f = world(IVec2::ONE, |r| {
            let belt = r.definitions.get_mut(&1).unwrap();
            belt.rate = 2;
            belt.max_variety = 2;
            r.definitions.get_mut(&3).unwrap().max_variety = 1;
        });
        let a = place(&mut f, 1, 0);
        let b = place(&mut f, 3, 1);
        let inv = f.get_block_inventory(a, INPUT).unwrap();
        for kind in [0, 1] {
            f.insert_item(inv, item(kind, 1)).unwrap();
        }
        run(&mut f, 2);
        assert_eq!(count(&f, b, 1), 1);
        assert_eq!(count(&f, a, 0), 1);
    }

    #[test]
    fn loop_moves_once_and_stops_when_full() {
        use Direction::*;
        let mut f = world(IVec2::ONE, |r| {
            for (kind, input, output) in [(0, South, East), (1, West, South), (2, North, West), (3, East, North)] {
                let info = r.definitions.get_mut(&kind).unwrap();
                info.input = Some(Port { direction: input, offset: 0 });
                info.output = Some(Port { direction: output, offset: 0 });
                info.process = None;
                info.max_stack = 1;
            }
        });
        for (kind, coord) in [IVec2::ZERO, IVec2::X, IVec2::ONE, IVec2::Y].into_iter().enumerate() {
            f.insert_block(Block { coord, archetype_id: kind as u16, ..Default::default() }).unwrap();
        }
        f.insert_item(0, item(0, 1)).unwrap();
        run(&mut f, 9);
        assert_eq!(count(&f, 1, 0), 1);
        for id in [0, 2, 3] {
            f.insert_item(id, item(0, 1)).unwrap();
        }
        let version = f.get_item_page(0).unwrap().version;
        run(&mut f, 10);
        assert_eq!(f.get_item_page(0).unwrap().version, version);
        for id in 0..4 {
            assert_eq!(count(&f, id, 0), 1);
        }
    }
}
