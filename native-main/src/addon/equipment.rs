use super::CommandError;
pub(crate) use super::industry::find_equipment;
use super::{ItemEntitySystem, industry::*, inventory};
use godot::prelude::{VarDictionary, Vector2i, vdict};
use native_core::dataflow::{Block, BlockId, Dataflow, InventoryId, ItemStack};
use native_core::{IVec2, Vec2};
type Outcome = Result<(), CommandError>;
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
        .map_err(|_| "Not equipment")?;
    let cell = flow
        .find_resources::<AutomationResource>()
        .map_err(|_| "Not equipment")?;
    let resource = cell.borrow().map_err(|_| "Not equipment")?;
    let info = resource.definitions.get(&kind).ok_or("Not equipment")?;
    if info.belt {
        return Err("Select both line endpoints".into());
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
        return Err("Cannot place equipment here".into());
    }
    let bag = crate::addon::inventory::global(flow).ok_or("Shared inventory not found")?;
    if flow.get_item_amount(bag, info.item_id).unwrap_or(0) == 0 {
        return Err(CommandError::MissingItems("Equipment item required"));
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
        .map_err(|_| "Equipment item required")?;
    let Ok(_) = flow.insert_block(Block {
        coord,
        archetype_id: kind,
        ..Default::default()
    }) else {
        flow.insert_item(bag, item)
            .expect("restore equipment after failed placement");
        return Err("Cannot place equipment".into());
    };
    Ok(())
}

pub(crate) fn remove(flow: &mut Dataflow, coord: IVec2) -> Outcome {
    let id = find_equipment(flow, coord).map_err(CommandError::NotFound)?;
    let cell = flow
        .find_resources::<AutomationResource>()
        .map_err(|_| "Equipment not found")?;
    let block = flow.get_block(id).map_err(|_| "Equipment not found")?;
    let size = flow
        .get_block_archetype(block.archetype_id)
        .map_err(|_| "Equipment not found")?
        .size;
    let center = block.coord.as_vec2() + size.as_vec2() * 0.5;
    let r = cell.borrow().map_err(|_| "Cannot remove equipment")?;
    let info = &r.definitions[&block.archetype_id];
    let mut items = vec![ItemStack {
        archetype_id: info.item_id,
        amount: 1,
    }];
    for &role in info.inventory_roles() {
        let inventory_id = info
            .inventory(flow, id, role)
            .ok_or("Inventory not found")?;
        items.extend_from_slice(
            &flow
                .get_inventory(inventory_id)
                .map_err(|_| "Cannot read inventory")?
                .stacks,
        );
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
                    .map_err(|_| "Failed to spawn item")?,
            );
        }
        flow.remove_block(id)
            .map_err(|_| "Cannot remove equipment")?;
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
        "Stopped"
    } else if ticks > 0 && state.elapsed == ticks {
        "Output full"
    } else if !enabled {
        "Stopping after processing"
    } else if state.elapsed > 0 {
        "Processing"
    } else if info.process.as_ref().is_some_and(|recipe| {
        recipe.take.iter().any(|item| {
            let input = info.inventory(flow, id, INPUT).unwrap();
            flow.get_item_amount(input, item.archetype_id).unwrap() < item.amount
        })
    }) {
        "Insufficient materials"
    } else {
        "Running"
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
