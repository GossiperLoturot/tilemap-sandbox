use glam::*;
use godot::prelude::*;
use native_core as core;

use crate::addon::{CommandError, equipment, inventory, item_entity};
use crate::types;

type Outcome = Result<(), CommandError>;

pub struct Edge {
    pub from: core::dataflow::BlockId,
    pub to: core::dataflow::BlockId,
    pub id: i64,
    pub path: Vec<IVec2>,
    pub cost: core::dataflow::ItemStack,
    pub duration: u32,
    pub left: u32,
    pub waiting: u64,
    pub cargo: Option<core::dataflow::ItemStack>,
}

impl Edge {
    pub fn refund(&self) -> impl Iterator<Item = core::dataflow::ItemStack> {
        std::iter::once(self.cost).chain(self.cargo)
    }
}

pub struct LogisticsResource {
    ticks_per_cell: u32,
    item_priorities: Vec<usize>,
    edges: Vec<Edge>,
    serial: i64,
    last_sent: ahash::AHashMap<core::dataflow::BlockId, i64>,
}

impl core::dataflow::Resource for LogisticsResource {}

impl LogisticsResource {
    pub fn new(ticks_per_cell: u32, item_priorities: Vec<usize>) -> Self {
        Self {
            ticks_per_cell,
            item_priorities,
            edges: Vec::new(),
            serial: 0,
            last_sent: ahash::AHashMap::new(),
        }
    }

    pub fn refund_for_block(&self, id: core::dataflow::BlockId) -> Vec<core::dataflow::ItemStack> {
        let mut items = Vec::new();
        for edge in self.edges.iter().filter(|e| e.from == id || e.to == id) {
            items.extend(edge.refund());
        }
        items
    }

    pub fn remove_block(&mut self, id: core::dataflow::BlockId) {
        self.edges.retain(|e| e.from != id && e.to != id);
        self.last_sent.remove(&id);
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }
}

fn def<'a>(
    f: &core::dataflow::Dataflow,
    eq: &'a equipment::EquipmentResource,
    id: core::dataflow::BlockId,
) -> &'a equipment::EquipmentInfo {
    eq.definition(f.get_block(id).unwrap().archetype_id)
        .unwrap()
}

pub fn can_connect(f: &core::dataflow::Dataflow, path: &[IVec2]) -> bool {
    validate_connection(f, path).is_ok()
}

fn validate_connection(
    f: &core::dataflow::Dataflow,
    path: &[IVec2],
) -> Result<
    (
        core::dataflow::BlockId,
        core::dataflow::BlockId,
        core::dataflow::ItemStack,
        u32,
    ),
    CommandError,
> {
    if path.len() < 2 {
        return Err("Select a destination".into());
    }
    let from = equipment::find_equipment(f, path[0])?;
    let to = equipment::find_equipment(f, *path.last().unwrap())?;
    let eq_cell = f.find_resources::<equipment::EquipmentResource>().unwrap();
    let eq = eq_cell.borrow().unwrap();
    let log_cell = f.find_resources::<LogisticsResource>().unwrap();
    let log = log_cell.borrow().unwrap();
    if from == to
        || !def(f, &eq, from).output
        || !def(f, &eq, to).input
        || log.edges.iter().any(|e| e.from == from && e.to == to)
    {
        return Err("Cannot connect these endpoints".into());
    }
    let mut dist = 0u32;
    for p in path.windows(2) {
        if p[0].x != p[1].x && p[0].y != p[1].y {
            return Err("Use horizontal or vertical segments".into());
        }
        dist = dist
            .saturating_add(p[0].x.abs_diff(p[1].x))
            .saturating_add(p[0].y.abs_diff(p[1].y));
    }
    let belt = eq
        .definitions()
        .values()
        .find(|i| i.belt)
        .ok_or("Belt is not defined")?;
    let cost = core::dataflow::ItemStack {
        archetype_id: belt.item_id,
        amount: 1,
    };
    let duration = (dist.saturating_mul(log.ticks_per_cell) / belt.rate).max(1);
    if f.get_item_amount(inventory::global(f).unwrap(), cost.archetype_id)
        .unwrap_or_default()
        == 0
    {
        return Err(CommandError::MissingItems("Not enough belts"));
    }
    Ok((from, to, cost, duration))
}

pub fn link(f: &mut core::dataflow::Dataflow, path: Vec<IVec2>) -> Result<i64, CommandError> {
    let (from, to, cost, duration) = validate_connection(f, &path)?;
    let cell = f.find_resources::<LogisticsResource>().unwrap();
    let mut log = cell.borrow_mut().unwrap();
    f.remove_item(inventory::global(f).unwrap(), cost)
        .map_err(|_| CommandError::MissingItems("Not enough belts"))?;
    log.serial += 1;
    let id = log.serial;
    log.edges.push(Edge {
        from,
        to,
        path,
        cost,
        duration,
        left: 0,
        waiting: 0,
        cargo: None,
        id,
    });
    Ok(id)
}

pub fn unlink(f: &mut core::dataflow::Dataflow, id: i64) -> Outcome {
    let cell = f.find_resources::<LogisticsResource>().unwrap();
    let mut log = cell.borrow_mut().unwrap();
    let i = log
        .edges
        .iter()
        .position(|e| e.id == id)
        .ok_or("Line not found")?;
    let pos = log.edges[i].path[0].as_vec2() + Vec2::splat(0.5);
    let mut drops = vec![];
    for item in log.edges[i].refund() {
        match item_entity::ItemEntitySystem::spawn(f, pos, item) {
            Ok(d) => drops.push(d),
            Err(_) => {
                for d in drops {
                    let _ = f.remove_entity(d);
                }
                return Err("Failed to recover items".into());
            }
        }
    }
    log.edges.remove(i);
    for d in drops {
        item_entity::recover(f, d);
    }
    Ok(())
}

pub fn transport(
    f: &mut core::dataflow::Dataflow,
    eq: &equipment::EquipmentResource,
    log: &mut LogisticsResource,
) {
    let count = log.edges.len();
    if count == 0 {
        return;
    }
    let base = inventory::global(f).unwrap();
    let mut used = ahash::AHashMap::<core::dataflow::BlockId, u32>::new();
    // Start after the last successful edge per sender. Oldest blocked cargo arrives first.
    let mut indices: Vec<_> = (0..count).collect();
    for arrival in [false, true] {
        if arrival {
            indices.sort_unstable_by_key(|&i| {
                let e = &log.edges[i];
                (std::cmp::Reverse(e.waiting), e.id)
            });
        } else {
            indices.sort_unstable_by_key(|&i| {
                let e = &log.edges[i];
                let last = log.last_sent.get(&e.from).copied().unwrap_or(0);
                (e.from, e.id <= last, e.id)
            });
        }
        for &i in &indices {
            let (a, b, cargo) = {
                let e = &log.edges[i];
                (e.from, e.to, e.cargo)
            };
            if eq.states()[&a].stop_requested || eq.states()[&b].stop_requested {
                continue;
            }
            if arrival {
                let Some(item) = cargo else { continue };
                let dest = {
                    let dst = def(f, eq, b);
                    if dst.role == "inlet" {
                        base
                    } else {
                        dst.inventory(f, b, equipment::INPUT).unwrap()
                    }
                };
                let e = &mut log.edges[i];
                e.left = e.left.saturating_sub(1);
                if e.left == 0 {
                    if f.insert_item(dest, item).is_ok() {
                        e.cargo = None;
                        e.waiting = 0;
                    } else {
                        e.waiting = e.waiting.saturating_add(1);
                    }
                }
            } else if cargo.is_none() {
                let src = def(f, eq, a);
                let dst = def(f, eq, b);
                let budget = used.entry(a).or_default();
                if *budget >= src.rate {
                    continue;
                }
                let inv = src
                    .inventory(
                        f,
                        a,
                        if src.process.is_some() {
                            equipment::OUTPUT
                        } else {
                            equipment::INPUT
                        },
                    )
                    .unwrap();
                let Some(stack) = f
                    .get_inventory(inv)
                    .unwrap()
                    .stacks
                    .iter()
                    .filter(|s| dst.accepts_item(s.archetype_id))
                    .min_by_key(|s| log.item_priorities[s.archetype_id as usize])
                else {
                    continue;
                };
                let item = core::dataflow::ItemStack {
                    amount: 1,
                    ..*stack
                };
                if f.remove_item(inv, item).is_ok() {
                    let e = &mut log.edges[i];
                    let edge_id = e.id;
                    e.cargo = Some(item);
                    e.left = e.duration;
                    *budget += 1;
                    log.last_sent.insert(a, edge_id);
                }
            }
        }
    }
}

// Reachability starts only at real sources. Cycles alone cannot certify supply.
pub fn supplied(
    f: &core::dataflow::Dataflow,
    eq: &equipment::EquipmentResource,
    log: &LogisticsResource,
) -> ahash::AHashSet<u16> {
    let mut reach = ahash::AHashSet::new();
    let mut result = ahash::AHashSet::new();
    loop {
        let n = reach.len();
        for e in &log.edges {
            if eq.states()[&e.from].stop_requested || eq.states()[&e.to].stop_requested {
                continue;
            }
            let src = def(f, eq, e.from);
            let mut outputs = vec![];
            if let Some(p) = &src.process {
                if p.take
                    .iter()
                    .all(|s| reach.contains(&(e.from, s.archetype_id)))
                {
                    outputs.extend(p.give.iter().map(|s| s.archetype_id));
                }
            }
            for key in outputs {
                if def(f, eq, e.to).role == "inlet" && src.process.is_some() {
                    result.insert(key);
                }
                reach.insert((e.to, key));
            }
        }
        if reach.len() == n {
            break;
        }
    }
    result
}

pub fn lines(f: &core::dataflow::Dataflow, id: Option<i64>) -> Array<Gd<types::LineInfo>> {
    let c = f.find_resources::<LogisticsResource>().unwrap();
    let log = c.borrow().unwrap();
    log.edges
        .iter()
        .filter(|e| id.is_none_or(|i| i == e.id))
        .map(|e| {
            let path: PackedVector2Array = e
                .path
                .iter()
                .map(|p| Vector2::new(p.x as f32 + 0.5, p.y as f32 + 0.5))
                .collect();

            types::LineInfo::make(
                e.id,
                path,
                if e.cargo.is_some() {
                    1. - e.left as f32 / e.duration as f32
                } else {
                    -1.
                },
                e.cargo.is_some() && e.left == 0,
            )
        })
        .collect()
}
