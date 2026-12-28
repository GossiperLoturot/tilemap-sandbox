use super::*;
use godot::prelude::{PackedVector2Array, VarArray, Vector2};
use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Default)]
pub(super) struct Industry {
    pub(super) edges: Vec<Edge>,
    serial: i64,
    pub(super) active: Option<BlockId>,
    queue: VecDeque<usize>,
    job: Option<Job>,
    deliveries: Vec<ItemStack>,
    message: String,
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
fn supplied(f: &Dataflow, r: &R) -> HashSet<u16> {
    let mut reach = HashSet::new();
    let mut result = HashSet::new();
    loop {
        let n = reach.len();
        for e in &r.net.edges {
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
type Stock = BTreeMap<u16, u32>;
struct Job {
    steps: VecDeque<usize>,
    held: Stock,
    left: u32,
}
#[derive(Default)]
struct Plan {
    stock: Stock,
    steps: VecDeque<usize>,
    score: u32,
    wait: bool,
    detail: String,
}
fn free(f: &Dataflow, r: &R, kind: u16) -> Option<BlockId> {
    r.states
        .iter()
        .filter(|(id, s)| {
            !s.stop_requested
                && s.elapsed == 0
                && r.net.active != Some(**id)
                && f.get_block(**id).unwrap().archetype_id == kind
        })
        .map(|(&id, _)| id)
        .min()
}
fn stock(f: &Dataflow) -> Stock {
    f.get_inventory(crate::addon::inventory::global(f).unwrap())
        .unwrap()
        .stacks
        .iter()
        .map(|s| (s.archetype_id, s.amount))
        .collect()
}
fn title(f: &Dataflow, k: u16) -> &str {
    &f.get_item_archetype(k).unwrap().display_name
}
impl Plan {
    fn expand(
        &mut self,
        f: &Dataflow,
        r: &R,
        auto: &HashSet<u16>,
        idx: usize,
        path: &mut Vec<usize>,
    ) -> Result<(), &'static str> {
        if path.contains(&idx) || path.len() > 64 || self.steps.len() > 1024 {
            return Err("循環または工程過多");
        }
        path.push(idx);
        let p = &r.recipes[idx];
        if p.take.is_empty() {
            return Err("自動生産専用");
        }
        let score = if let Some(m) = p.machine {
            if free(f, r, m).is_none() {
                return Err("必要機械に空きなし");
            }
            p.score.div_ceil(2)
        } else {
            p.score
        };
        self.score = self.score.saturating_add(score);
        self.detail += &format!("{} +{}  ", title(f, p.give[0].archetype_id), score);
        for s in &p.take {
            let key = s.archetype_id;
            let mut need = s.amount;
            while need > 0 {
                let slot = self.stock.entry(key).or_default();
                let used = need.min(*slot);
                *slot -= used;
                need -= used;
                if need == 0 {
                    break;
                }
                if auto.contains(&key) {
                    self.wait = true;
                    self.detail += &format!("{}×{} 入荷待ち  ", title(f, key), need);
                    break;
                }
                let next = r
                    .recipes
                    .iter()
                    .position(|q| {
                        !q.take.is_empty() && q.give.iter().any(|i| i.archetype_id == key)
                    })
                    .ok_or("原料不足")?;
                self.expand(f, r, auto, next, path)?;
                for i in &r.recipes[next].give {
                    *self.stock.entry(i.archetype_id).or_default() += i.amount;
                }
            }
        }
        self.steps.push_back(idx);
        path.pop();
        Ok(())
    }
}
fn plan(f: &Dataflow, r: &R, i: usize, auto: &HashSet<u16>) -> Result<Plan, &'static str> {
    let p = r.recipes.get(i).ok_or("レシピなし")?;
    let mut x = Plan {
        stock: stock(f),
        ..Default::default()
    };
    if auto.contains(&p.give[0].archetype_id) {
        return Err("自動納入対象");
    }
    x.expand(f, r, auto, i, &mut vec![])?;
    if x.score > r.craft_limit {
        return Err("スコア上限超過");
    }
    Ok(x)
}
pub(crate) fn order(f: &mut Dataflow, i: i32) -> Outcome {
    let cell = f.find_resources::<R>().unwrap();
    let mut r = cell.borrow_mut().unwrap();
    if i < 0 {
        if let Some(j) = &r.net.job {
            let base = crate::addon::inventory::global(f).unwrap();
            let inventory = f.get_inventory(base).unwrap();
            let limits = f.get_inventory_archetype(inventory.archetype_id).unwrap();
            let mut variety = inventory.stacks.len();
            for (&key, &amount) in &j.held {
                if amount == 0 {
                    continue;
                }
                let capacity = f.get_item_capacity(base, key).unwrap();
                if capacity == limits.max_stack {
                    variety += 1;
                }
                if amount > capacity || variety > limits.max_variety as usize {
                    return Err(CommandError::Full("拠点満杯"));
                }
            }
            for (&archetype_id, &amount) in &j.held {
                if amount > 0 {
                    f.insert_item(
                        base,
                        ItemStack {
                            archetype_id,
                            amount,
                        },
                    )
                    .unwrap();
                }
            }
        }
        r.net.job = None;
        r.net.active = None;
        r.net.queue.pop_front();
        r.net.message.clear();
    } else {
        if !valid(&r, i) {
            return Err("無効なレシピ".into());
        }
        plan(f, &r, i as usize, &supplied(f, &r))?;
        r.net.queue.push_back(i as usize);
    }
    Ok(())
}
pub(super) fn industry_tick(f: &mut Dataflow, r: &mut R) {
    let Some(&idx) = r.net.queue.front() else {
        return;
    };
    let base = crate::addon::inventory::global(f).unwrap();
    if r.net.job.is_none() {
        let auto = supplied(f, r);
        if auto.contains(&r.recipes[idx].give[0].archetype_id) {
            r.net.queue.pop_front();
            r.net.message = "自動納入に切替".into();
            return;
        }
        let p = match plan(f, r, idx, &auto) {
            Ok(x) => x,
            Err(m) => {
                r.net.message = m.into();
                return;
            }
        };
        if p.wait {
            r.net.message = "入荷待ち".into();
            return;
        }
        // Reserve only external inputs. Intermediate products stay in the job until completion.
        let mut held = Stock::new();
        let mut produced = Stock::new();
        for &i in &p.steps {
            for s in &r.recipes[i].take {
                let n = produced.entry(s.archetype_id).or_default();
                let used = (*n).min(s.amount);
                *n -= used;
                *held.entry(s.archetype_id).or_default() += s.amount - used;
            }
            for s in &r.recipes[i].give {
                *produced.entry(s.archetype_id).or_default() += s.amount;
            }
        }
        for (&key, &amount) in &held {
            if f.get_item_amount(base, key).unwrap() < amount {
                return;
            }
        }
        for (&archetype_id, &amount) in &held {
            if amount > 0 {
                f.remove_item(
                    base,
                    ItemStack {
                        archetype_id,
                        amount,
                    },
                )
                .unwrap();
            }
        }
        r.net.job = Some(Job {
            steps: p.steps,
            held,
            left: 0,
        });
    }
    let j = r.net.job.as_ref().unwrap();
    if let Some(&i) = j.steps.front() {
        let p = &r.recipes[i];
        if j.left == 0 {
            if let Some(m) = p.machine {
                let Some(id) = free(f, r, m) else {
                    r.net.message = "機械待ち".into();
                    return;
                };
                r.net.active = Some(id);
            }
            r.net.job.as_mut().unwrap().left = p.ticks;
        }
        let j = r.net.job.as_mut().unwrap();
        j.left -= 1;
        r.net.message = format!(
            "{} 製造中  残り {} tick",
            title(f, p.give[0].archetype_id),
            j.left
        );
        if j.left == 0 {
            for s in &p.take {
                *j.held.get_mut(&s.archetype_id).unwrap() -= s.amount;
            }
            for s in &p.give {
                *j.held.entry(s.archetype_id).or_default() += s.amount;
            }
            j.steps.pop_front();
            r.net.active = None;
        }
    } else {
        let inventory = f.get_inventory(base).unwrap();
        let limits = f.get_inventory_archetype(inventory.archetype_id).unwrap();
        let mut variety = inventory.stacks.len();
        for (&key, &amount) in &j.held {
            if amount == 0 {
                continue;
            }
            let capacity = f.get_item_capacity(base, key).unwrap();
            if capacity == limits.max_stack {
                variety += 1;
            }
            if amount > capacity || variety > limits.max_variety as usize {
                r.net.message = "納入待ち・拠点満杯".into();
                return;
            }
        }
        for (&archetype_id, &amount) in &j.held {
            if amount > 0 {
                f.insert_item(
                    base,
                    ItemStack {
                        archetype_id,
                        amount,
                    },
                )
                .unwrap();
            }
        }
        r.net.message = format!("{} 納入完了", title(f, r.recipes[idx].give[0].archetype_id));
        r.net.deliveries.extend(r.recipes[idx].give.iter().copied());
        r.net.job = None;
        r.net.queue.pop_front();
    }
}

fn valid(r: &R, i: i32) -> bool {
    r.recipes
        .get(i as usize)
        .is_some_and(|p| !p.take.is_empty() && !p.give.is_empty())
}
pub(crate) fn can_order(f: &Dataflow, i: i32) -> bool {
    let c = f.find_resources::<R>().unwrap();
    let r = c.borrow().unwrap();
    valid(&r, i) && plan(f, &r, i as usize, &supplied(f, &r)).is_ok()
}
pub(crate) fn current(f: &Dataflow) -> Option<Gd<OrderInfo>> {
    let c = f.find_resources::<R>().ok()?;
    let r = c.borrow().ok()?;
    let j = r.net.job.as_ref();
    Some(OrderInfo::make(
        *r.net.queue.front()? as i64,
        j.is_some(),
        j.and_then(|x| x.steps.front()).map_or(-1, |v| *v as i64),
        j.map_or(0, |x| x.left as i64),
        j.map_or(0, |x| x.steps.len() as i64),
    ))
}
use crate::types::{LineInfo, OrderInfo, RecipeInfo, stacks};
use godot::prelude::{Array, Gd};
pub(crate) fn recipes(f: &Dataflow) -> Vec<Gd<RecipeInfo>> {
    let c = f.find_resources::<R>().unwrap();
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
            )
        })
        .collect()
}
pub(crate) fn drain_deliveries(f: &Dataflow) -> Vec<ItemStack> {
    let c = f.find_resources::<R>().unwrap();
    std::mem::take(&mut c.borrow_mut().unwrap().net.deliveries)
}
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
pub(crate) fn snapshot(f: &Dataflow) -> VarDictionary {
    let cell = f.find_resources::<R>().unwrap();
    let r = cell.borrow().unwrap();
    let mut result = VarDictionary::new();
    let auto = supplied(f, &r);
    let mut recipes = VarArray::new();
    let mut nodes = VarArray::new();
    for (idx, p) in r.recipes.iter().enumerate() {
        if p.take.is_empty() {
            continue;
        }
        let materials = p
            .take
            .iter()
            .map(|s| {
                format!(
                    "{} {}/{}",
                    title(f, s.archetype_id),
                    f.get_item_amount(crate::addon::inventory::global(f).unwrap(), s.archetype_id)
                        .unwrap(),
                    s.amount
                )
            })
            .collect::<Vec<_>>()
            .join("  ");
        let machine = p
            .machine
            .and_then(|m| r.catalog.iter().find(|x| x.0 == m))
            .map_or("手作業", |x| x.1.as_str());
        let preview = plan(f, &r, idx, &auto);
        let desc = match &preview {
            Ok(x) => format!(
                "{} / {}   {} tick   {}",
                x.score,
                r.craft_limit,
                x.steps
                    .iter()
                    .map(|&i| r.recipes[i].ticks as u64)
                    .sum::<u64>(),
                x.detail
            ),
            Err(m) => m.to_string(),
        };
        let label = format!(
            "{} ×{}   {}  ·  {}   基本 {}\n{}",
            title(f, p.give[0].archetype_id),
            p.give[0].amount,
            machine,
            materials,
            p.score,
            desc
        );
        recipes.push(&vdict! {"id"=>idx as i32,"label"=>label.as_str(),"ok"=>preview.is_ok()});
    }
    drop(r);
    let r = cell.borrow().unwrap();
    let mut ids: Vec<_> = r.states.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let b = f.get_block(id).unwrap();
        let pos = Vector2i::new(b.coord.x, b.coord.y);
        let d = inspect(f, b.coord);
        nodes.push(&vdict! {"pos"=>pos,"kind"=>b.archetype_id,"status"=>&d.get("status").unwrap()});
    }
    result.set("recipes", &recipes);
    result.set("nodes", &nodes);
    let base = f
        .get_inventory(crate::addon::inventory::global(f).unwrap())
        .unwrap();
    result.set(
        "limit",
        f.get_inventory_archetype(base.archetype_id)
            .unwrap()
            .max_stack,
    );
    result.set("message", r.net.message.as_str());
    result.set("orders", r.net.queue.len() as i32);
    let orders = r
        .net
        .queue
        .iter()
        .map(|&i| title(f, r.recipes[i].give[0].archetype_id))
        .collect::<Vec<_>>()
        .join(" → ");
    result.set("queue", orders.as_str());
    result
}