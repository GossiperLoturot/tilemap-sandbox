use super::{industry::*, logistics::transport};
use native_core::{
    IVec2,
    dataflow::{BlockId, Dataflow, DataflowError, InventoryId},
};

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
