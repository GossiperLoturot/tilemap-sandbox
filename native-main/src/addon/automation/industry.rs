use super::*;
use godot::prelude::{PackedVector2Array, Vector2};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct LogisticsState {
    pub(super) edges: Vec<Edge>,
    serial: i64,
}
pub(super) struct Edge {
    pub(super) from: BlockId,
    pub(super) to: BlockId,
    id: i64,
    path: Vec<IVec2>,
    cost: ItemStack,
    duration: u32,
    left: u32,
    waiting: u64,
    cargo: Option<ItemStack>,
}
impl Edge {
    pub(super) fn refund(&self) -> impl Iterator<Item = ItemStack> {
        std::iter::once(self.cost).chain(self.cargo)
    }
}
type R = AutomationResource;
fn def<'a>(f: &Dataflow, r: &'a R, id: BlockId) -> &'a AutomationInfo {
    &r.definitions[&f.get_block(id).unwrap().archetype_id]
}
pub(super) fn role<'a>(f: &Dataflow, r: &'a R, id: BlockId) -> &'a str {
    &def(f, r, id).role
}
pub(super) fn connected(f: &Dataflow, r: &R, c: IVec2, skip: Option<BlockId>) -> bool {
    let mut stack = vec![c];
    let mut seen = HashSet::new();
    while let Some(p) = stack.pop() {
        for d in [IVec2::X, -IVec2::X, IVec2::Y, -IVec2::Y] {
            let Some(&id) = f.find_block_with_point(p + d) else {
                continue;
            };
            if Some(id) == skip || !r.states.contains_key(&id) || !seen.insert(id) {
                continue;
            }
            match role(f, r, id) {
                "warehouse" => return true,
                "storage" | "inlet" => stack.push(p + d),
                _ => {}
            }
        }
    }
    false
}
pub(crate) fn can_connect(f: &Dataflow, path: &[IVec2]) -> bool {
    validate_connection(f, path).is_ok()
}

fn validate_connection(
    f: &Dataflow,
    path: &[IVec2],
) -> Result<(BlockId, BlockId, ItemStack, u32), CommandError> {
    if path.len() < 2 {
        return Err("接続先を選択".into());
    }
    let from = find_equipment(f, path[0])?;
    let to = find_equipment(f, *path.last().unwrap())?;
    let cell = f.find_resources::<R>().unwrap();
    let r = cell.borrow().unwrap();
    if from == to
        || !def(f, &r, from).output
        || !def(f, &r, to).input
        || r.net.edges.iter().any(|e| e.from == from && e.to == to)
    {
        return Err("接続できません".into());
    }
    let mut dist = 0u32;
    for p in path.windows(2) {
        if p[0].x != p[1].x && p[0].y != p[1].y {
            return Err("直角に接続してください".into());
        }
        dist = dist
            .saturating_add(p[0].x.abs_diff(p[1].x))
            .saturating_add(p[0].y.abs_diff(p[1].y));
    }
    let belt = r
        .definitions
        .values()
        .find(|i| i.belt)
        .ok_or("ベルト未定義")?;
    let cost = ItemStack {
        archetype_id: belt.item_id,
        amount: 1,
    };
    let duration = (dist.saturating_mul(r.ticks_per_cell) / belt.rate).max(1);
    if f.get_item_amount(
        crate::addon::inventory::global(f).unwrap(),
        cost.archetype_id,
    )
    .unwrap_or_default()
        == 0
    {
        return Err(CommandError::MissingItems("ベルト不足"));
    }
    Ok((from, to, cost, duration))
}

pub(crate) fn link(f: &mut Dataflow, path: Vec<IVec2>) -> Result<i64, CommandError> {
    let (from, to, cost, duration) = validate_connection(f, &path)?;
    let cell = f.find_resources::<R>().unwrap();
    let mut r = cell.borrow_mut().unwrap();
    f.remove_item(crate::addon::inventory::global(f).unwrap(), cost)
        .map_err(|_| CommandError::MissingItems("ベルト不足"))?;
    r.net.serial += 1;
    let id = r.net.serial;
    r.net.edges.push(Edge {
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
pub(crate) fn unlink(f: &mut Dataflow, id: i64) -> Outcome {
    let cell = f.find_resources::<R>().unwrap();
    let mut r = cell.borrow_mut().unwrap();
    let i = r
        .net
        .edges
        .iter()
        .position(|e| e.id == id)
        .ok_or("配管なし")?;
    let pos = r.net.edges[i].path[0].as_vec2() + Vec2::splat(0.5);
    let mut drops = vec![];
    for item in r.net.edges[i].refund() {
        match ItemEntitySystem::spawn(f, pos, item) {
            Ok(d) => drops.push(d),
            Err(_) => {
                for d in drops {
                    let _ = f.remove_entity(d);
                }
                return Err("回収失敗".into());
            }
        }
    }
    r.net.edges.remove(i);
    for d in drops {
        super::super::item_entity::recover(f, d);
    }
    Ok(())
}
pub(super) fn transport(f: &mut Dataflow, r: &mut R) {
    let count = r.net.edges.len();
    if count == 0 {
        return;
    }
    let base = crate::addon::inventory::global(f).unwrap();
    let mut used = AHashMap::<BlockId, u32>::new();
    // Start after the last successful edge per sender. Oldest blocked cargo arrives first.
    let mut indices: Vec<_> = (0..count).collect();
    for arrival in [false, true] {
        if arrival {
            indices.sort_unstable_by_key(|&i| {
                let e = &r.net.edges[i];
                (std::cmp::Reverse(e.waiting), e.id)
            });
        } else {
            indices.sort_unstable_by_key(|&i| {
                let e = &r.net.edges[i];
                (e.from, e.id <= r.states[&e.from].last_sent, e.id)
            });
        }
        for &i in &indices {
            let e = &r.net.edges[i];
            let (a, b) = (e.from, e.to);
            let state = &r.states[&a];
            if state.stop_requested || r.states[&b].stop_requested {
                continue;
            }
            let src = def(f, r, a);
            let dst = def(f, r, b);
            if arrival {
                let Some(item) = e.cargo else { continue };
                let dest = if dst.role == "inlet" {
                    base
                } else {
                    dst.inventory(f, b, INPUT).unwrap()
                };
                let e = &mut r.net.edges[i];
                e.left = e.left.saturating_sub(1);
                if e.left == 0 {
                    if f.insert_item(dest, item).is_ok() {
                        e.cargo = None;
                        e.waiting = 0;
                    } else {
                        e.waiting = e.waiting.saturating_add(1);
                    }
                }
            } else if e.cargo.is_none() {
                let budget = used.entry(a).or_default();
                if *budget >= src.rate {
                    continue;
                }
                let inv = src
                    .inventory(f, a, if src.process.is_some() { OUTPUT } else { INPUT })
                    .unwrap();
                let Some(stack) = f
                    .get_inventory(inv)
                    .unwrap()
                    .stacks
                    .iter()
                    .filter(|s| dst.accepts_item(s.archetype_id))
                    .min_by_key(|s| r.item_priorities[s.archetype_id as usize])
                else {
                    continue;
                };
                let item = ItemStack {
                    amount: 1,
                    ..*stack
                };
                if f.remove_item(inv, item).is_ok() {
                    let e = &mut r.net.edges[i];
                    e.cargo = Some(item);
                    e.left = e.duration;
                    *budget += 1;
                    r.states.get_mut(&a).unwrap().last_sent = e.id;
                }
            }
        }
    }
}

// Reachability starts only at real sources. Cycles alone cannot certify supply.
pub(in crate::addon) fn supplied(f: &Dataflow, r: &R) -> HashSet<u16> {
    let mut reach = HashSet::new();
    let mut result = HashSet::new();
    loop {
        let n = reach.len();
        for e in &r.net.edges {
            if r.states[&e.from].stop_requested || r.states[&e.to].stop_requested {
                continue;
            }
            let src = def(f, r, e.from);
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
                if role(f, r, e.to) == "inlet" && src.process.is_some() {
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
use crate::types::LineInfo;
use godot::prelude::{Array, Gd};

pub(crate) fn lines(f: &Dataflow, id: Option<i64>) -> Array<Gd<LineInfo>> {
    let c = f.find_resources::<R>().unwrap();
    let r = c.borrow().unwrap();
    r.net
        .edges
        .iter()
        .filter(|e| id.is_none_or(|i| i == e.id))
        .map(|e| {
            let path: PackedVector2Array = e
                .path
                .iter()
                .map(|p| Vector2::new(p.x as f32 + 0.5, p.y as f32 + 0.5))
                .collect();

            LineInfo::make(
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
