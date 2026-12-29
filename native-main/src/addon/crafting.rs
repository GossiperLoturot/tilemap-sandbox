//! Synchronous manual crafting. All intermediate stock belongs to a single call.
use godot::prelude::*;
use native_core as core;

use crate::addon::{equipment, inventory, logistics};
use crate::types;

#[derive(Clone)]
pub struct Recipe {
    pub score: u32,
    pub machine: Option<u16>,
    pub ticks: u32,
    pub take: Vec<core::dataflow::ItemStack>,
    pub give: Vec<core::dataflow::ItemStack>,
}

impl Recipe {
    pub fn to_process(&self) -> equipment::ProcessInfo {
        equipment::ProcessInfo {
            ticks: self.ticks,
            take: self.take.clone(),
            give: self.give.clone(),
        }
    }
}

pub struct CraftingResource {
    craft_limit: u32,
    recipes: Vec<Recipe>,
}

impl core::dataflow::Resource for CraftingResource {}

impl CraftingResource {
    pub fn new(craft_limit: u32, recipes: Vec<Recipe>) -> Self {
        Self {
            craft_limit,
            recipes,
        }
    }

    #[cfg(test)]
    pub fn recipes_mut(&mut self) -> &mut Vec<Recipe> {
        &mut self.recipes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Invalid,
    Machine,
    Missing,
    Score,
    Auto,
    Cycle,
    Full,
    Overflow,
}

#[derive(Default)]
pub struct CraftPlan {
    pub consumed: Vec<core::dataflow::ItemStack>,
    pub produced: Vec<core::dataflow::ItemStack>,
    pub machines: Vec<u16>,
    pub score: u64,
    pub limit: u32,
    pub error: Option<Failure>,
}

struct Planner<'a> {
    flow: &'a core::dataflow::Dataflow,
    crafting: &'a CraftingResource,
    equipment: &'a equipment::EquipmentResource,
    auto: ahash::AHashSet<u16>,
    stock: std::collections::BTreeMap<u16, u32>,
    path: Vec<usize>,
    steps: usize,
    result: CraftPlan,
}

impl Planner<'_> {
    fn expand(&mut self, index: usize) -> Result<(), Failure> {
        if self.steps >= 1024 || self.path.len() >= 64 || self.path.contains(&index) {
            return Err(Failure::Cycle);
        }
        self.steps += 1;
        self.path.push(index);
        let recipe = self
            .crafting
            .recipes
            .get(index)
            .filter(|p| !p.take.is_empty())
            .ok_or(Failure::Invalid)?;
        if let Some(kind) = recipe.machine {
            if !self.result.machines.contains(&kind) {
                self.result.machines.push(kind);
            }
            self.result.score += u64::from(recipe.score.div_ceil(2));
            if !equipment::available(self.flow, self.equipment, kind) {
                return Err(Failure::Machine);
            }
        } else {
            self.result.score += u64::from(recipe.score);
        }
        for input in &recipe.take {
            let key = input.archetype_id;
            let mut need = input.amount;
            while need > 0 {
                let held = self.stock.entry(key).or_default();
                let used = need.min(*held);
                *held -= used;
                need -= used;
                if need == 0 {
                    break;
                }
                if self.auto.contains(&key) {
                    return Err(Failure::Missing);
                }
                let next = self
                    .crafting
                    .recipes
                    .iter()
                    .position(|p| {
                        !p.take.is_empty() && p.give.iter().any(|s| s.archetype_id == key)
                    })
                    .ok_or(Failure::Missing)?;
                self.expand(next)?;
            }
        }
        for output in &recipe.give {
            let amount = self.stock.entry(output.archetype_id).or_default();
            *amount = amount.checked_add(output.amount).ok_or(Failure::Overflow)?;
        }
        self.path.pop();
        Ok(())
    }
}

pub fn plan(f: &core::dataflow::Dataflow, index: usize) -> CraftPlan {
    let cr_cell = f.find_resources::<CraftingResource>().unwrap();
    let cr = cr_cell.borrow().unwrap();
    let eq_cell = f.find_resources::<equipment::EquipmentResource>().unwrap();
    let eq = eq_cell.borrow().unwrap();
    let log_cell = f.find_resources::<logistics::LogisticsResource>().unwrap();
    let log = log_cell.borrow().unwrap();
    let bag = inventory::global(f).unwrap();
    let original: std::collections::BTreeMap<_, _> = f
        .get_inventory(bag)
        .unwrap()
        .stacks
        .iter()
        .map(|s| (s.archetype_id, s.amount))
        .collect();
    let mut planner = Planner {
        flow: f,
        crafting: &cr,
        equipment: &eq,
        auto: logistics::supplied(f, &eq, &log),
        stock: original.clone(),
        path: vec![],
        steps: 0,
        result: CraftPlan {
            limit: cr.craft_limit,
            ..Default::default()
        },
    };
    if cr
        .recipes
        .get(index)
        .is_some_and(|p| planner.auto.contains(&p.give[0].archetype_id))
    {
        planner.result.error = Some(Failure::Auto);
        return planner.result;
    }
    if let Err(e) = planner.expand(index) {
        planner.result.error = Some(e);
        return planner.result;
    }
    let mut result = planner.result;
    // Only exchange net differences; temporary intermediates never occupy inventory slots.
    for (archetype_id, after) in planner.stock {
        let before = original.get(&archetype_id).copied().unwrap_or_default();
        let amount = before.abs_diff(after);
        if amount == 0 {
            continue;
        }
        let delta = core::dataflow::ItemStack {
            archetype_id,
            amount,
        };
        if after < before {
            result.consumed.push(delta)
        } else {
            result.produced.push(delta)
        }
    }
    if result.score > u64::from(result.limit) {
        result.error = Some(Failure::Score)
    } else if !f.can_exchange_items(bag, &result.consumed, &result.produced) {
        result.error = Some(Failure::Full)
    }
    result
}

pub fn craft(f: &mut core::dataflow::Dataflow, index: usize) -> Result<(), Failure> {
    let p = plan(f, index);
    if let Some(e) = p.error {
        return Err(e);
    }
    f.exchange_items(inventory::global(f).unwrap(), &p.consumed, &p.produced)
        .map_err(|_| Failure::Full)
}

pub fn recipes(f: &core::dataflow::Dataflow) -> Vec<Gd<types::RecipeInfo>> {
    let c = f.find_resources::<CraftingResource>().unwrap();
    let r = c.borrow().unwrap();
    r.recipes
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.take.is_empty())
        .map(|(i, p)| {
            types::RecipeInfo::make(
                i as i64,
                types::stacks(&p.take),
                types::stacks(&p.give),
                p.ticks as i64,
                p.machine.map_or(-1, i64::from),
                p.score as i64,
            )
        })
        .collect()
}
