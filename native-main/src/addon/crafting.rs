//! Synchronous manual crafting. All intermediate stock belongs to a single call.
use super::{
    automation::{self, AutomationResource},
    inventory,
};
use native_core::dataflow::{Dataflow, ItemStack};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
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
pub(crate) struct CraftPlan {
    pub consumed: Vec<ItemStack>,
    pub produced: Vec<ItemStack>,
    pub machines: Vec<u16>,
    pub score: u64,
    pub limit: u32,
    pub error: Option<Failure>,
}

struct Planner<'a> {
    flow: &'a Dataflow,
    resource: &'a AutomationResource,
    auto: HashSet<u16>,
    stock: BTreeMap<u16, u32>,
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
        let r = self.resource;
        let recipe = r
            .recipes
            .get(index)
            .filter(|p| !p.take.is_empty())
            .ok_or(Failure::Invalid)?;
        if let Some(kind) = recipe.machine {
            if !self.result.machines.contains(&kind) {
                self.result.machines.push(kind);
            }
            self.result.score += u64::from(recipe.score.div_ceil(2));
            if !automation::available(self.flow, r, kind) {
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
                let next = r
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

pub(crate) fn plan(f: &Dataflow, index: usize) -> CraftPlan {
    let cell = f.find_resources::<AutomationResource>().unwrap();
    let r = cell.borrow().unwrap();
    let bag = inventory::global(f).unwrap();
    let original: BTreeMap<_, _> = f
        .get_inventory(bag)
        .unwrap()
        .stacks
        .iter()
        .map(|s| (s.archetype_id, s.amount))
        .collect();
    let mut planner = Planner {
        flow: f,
        resource: &r,
        auto: automation::supplied(f, &r),
        stock: original.clone(),
        path: vec![],
        steps: 0,
        result: CraftPlan {
            limit: r.craft_limit,
            ..Default::default()
        },
    };
    if r.recipes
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
        let delta = ItemStack {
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

pub(crate) fn craft(f: &mut Dataflow, index: usize) -> Result<(), Failure> {
    let p = plan(f, index);
    if let Some(e) = p.error {
        return Err(e);
    }
    f.exchange_items(inventory::global(f).unwrap(), &p.consumed, &p.produced)
        .map_err(|_| Failure::Full)
}

pub(crate) fn recipes(f: &Dataflow) -> Vec<godot::prelude::Gd<crate::types::RecipeInfo>> {
    use crate::types::{RecipeInfo, stacks};
    let c = f.find_resources::<AutomationResource>().unwrap();
    let r = c.borrow().unwrap();
    r.recipes
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.take.is_empty())
        .map(|(i, p)| {
            RecipeInfo::make(
                i as i64,
                stacks(&p.take),
                stacks(&p.give),
                p.ticks as i64,
                p.machine.map_or(-1, i64::from),
                p.score as i64,
            )
        })
        .collect()
}
