use glam::*;
use native_core as core;

use crate::addon::{equipment, logistics};

pub struct AutomationSystem;

impl AutomationSystem {
    pub fn process(
        flow: &mut core::dataflow::Dataflow,
        ticks: u64,
    ) -> Result<(), core::dataflow::DataflowError> {
        if ticks == 0 {
            return Ok(());
        }
        let eq_cell = flow.find_resources::<equipment::EquipmentResource>()?;
        let mut eq = eq_cell.borrow_mut()?;
        let log_cell = flow.find_resources::<logistics::LogisticsResource>()?;
        let mut log = log_cell.borrow_mut()?;

        // Positions and ownership cannot change during the catch-up loop.
        struct Machine {
            coord: IVec2,
            id: core::dataflow::BlockId,
            kind: u16,
            input: Option<core::dataflow::InventoryId>,
            processing: Option<core::dataflow::InventoryId>,
            output: core::dataflow::InventoryId,
        }
        let mut order = Vec::with_capacity(eq.states().len());
        for (&id, state) in eq.states() {
            if state.stop_requested && state.elapsed == 0 {
                continue;
            }
            let block = flow.get_block(id)?;
            let info = &eq.definitions()[&block.archetype_id];
            let input = info.inventory(flow, id, equipment::INPUT);
            let output = if info.process.is_some() {
                info.inventory(flow, id, equipment::OUTPUT)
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
                    processing: info.inventory(flow, id, equipment::PROCESSING),
                });
            }
        }
        order.sort_unstable_by_key(|machine| (machine.coord.x, machine.coord.y));
        for _ in 0..ticks {
            'machine: for &Machine {
                id,
                kind,
                input,
                processing,
                output,
                ..
            } in &order
            {
                let Some((info, state)) = eq.definition_and_state_mut(kind, id) else {
                    continue;
                };
                let Some(recipe) = &info.process else {
                    continue;
                };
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

            logistics::transport(flow, &eq, &mut log);
        }
        Ok(())
    }
}
