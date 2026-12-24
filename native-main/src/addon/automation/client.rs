use super::*;
use crate::addon::{PlayerSystem, inventory};
use godot::prelude::{VarDictionary, vdict};
use native_core::dataflow::Block;

type Outcome = Result<(), &'static str>;

pub fn catalog(f: &Dataflow) -> VarDictionary {
    let cell = f.find_resources::<AutomationResource>().unwrap();
    let r = cell.borrow().unwrap();

    let mut result = VarDictionary::new();
    for (id, name) in &r.catalog {
        let info = &r.definitions[id];
        let size = f.get_block_archetype(*id).unwrap().size;

        result.set(
            *id,
            &vdict! {
                "title" => name.as_str(), "input" => info.input.is_some(), "output" => info.output.is_some(),
                "size" => godot::prelude::Vector2i::new(size.x, size.y),
            },
        );
    }
    result
}

pub fn can_place(f: &Dataflow, kind: u16, c: IVec2) -> bool {
    let Ok(block) = f.get_block_archetype(kind) else { return false };
    f.find_block_with_rect(block.rect(c)).next().is_none()
        && f.find_resources::<AutomationResource>()
            .unwrap()
            .borrow()
            .unwrap()
            .definitions
            .contains_key(&kind)
}

pub fn place(f: &mut Dataflow, kind: u16, c: IVec2) -> Outcome {
    if !can_place(f, kind, c) {
        return Err("ここには配置できません");
    }
    f.insert_block(Block {
        coord: c,
        archetype_id: kind,
        ..Default::default()
    })
    .map(|_| ())
    .map_err(|_| "配置できません")
}

fn target(f: &Dataflow, c: IVec2) -> Result<BlockId, &'static str> {
    let id = *f.find_block_with_point(c).ok_or("設備がありません")?;
    f.find_resources::<AutomationResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .states
        .contains_key(&id)
        .then_some(id)
        .ok_or("設備ではありません")
}

pub fn remove(f: &mut Dataflow, c: IVec2) -> Outcome {
    let id = target(f, c)?;
    f.remove_block(id)
        .map(|_| ())
        .map_err(|_| "加工完了後に在庫を空にしてください")
}

pub fn enable(f: &mut Dataflow, c: IVec2, enabled: bool) -> Outcome {
    let id = target(f, c)?;
    let cell = f.find_resources::<AutomationResource>().unwrap();
    let mut r = cell.borrow_mut().unwrap();
    let state = r.states.get_mut(&id).unwrap();
    state.draining = !enabled;
    Ok(())
}

pub fn inspect(f: &Dataflow, c: IVec2) -> VarDictionary {
    let Ok(id) = target(f, c) else {
        return Default::default();
    };
    let kind = f.get_block(id).unwrap().archetype_id;
    let cell = f.find_resources::<AutomationResource>().unwrap();
    let r = cell.borrow().unwrap();
    let state = &r.states[&id];
    let info = &r.definitions[&kind];
    let ticks = info.process.as_ref().map_or(0, |p| p.ticks);
    let enabled = !state.draining;
    let status = if !enabled && state.elapsed == 0 {
        "停止中"
    } else if ticks > 0 && state.elapsed == ticks {
        "出力満杯"
    } else if !enabled {
        "加工後に停止"
    } else if state.elapsed > 0 {
        "加工中"
    } else if info.process.as_ref().is_some_and(|p| {
        !p.take.is_empty()
            && p.take.iter().any(|i| {
                f.get_item_amount(f.get_block_inventory(id, INPUT).unwrap(), i.archetype_id)
                    .unwrap()
                    < i.amount
            })
    }) {
        "材料不足"
    } else {
        "稼働中"
    };
    let mut slots = VarDictionary::new();
    for slot in [INPUT, PROCESSING, OUTPUT] {
        if let Some(inv) = f.get_block_inventory(id, slot) {
            slots.set(slot, &inventory::items(f, inv));
        }
    }
    vdict! {"kind"=>kind,"enabled"=>enabled,"status"=>status,"elapsed"=>state.elapsed,"ticks"=>ticks,"slots"=>&slots}
}

pub fn transfer(
    f: &mut Dataflow,
    c: IVec2,
    slot: u16,
    key: u16,
    amount: u32,
    deposit: bool,
) -> Outcome {
    let id = target(f, c)?;
    let bag = PlayerSystem::inventory(f).ok_or("プレイヤーがいません")?;
    let inv = f.get_block_inventory(id, slot).ok_or("在庫がありません")?;
    if slot == PROCESSING || (deposit && slot != INPUT) {
        return Err("移動できません");
    }
    if deposit {
        let cell = f.find_resources::<AutomationResource>().unwrap();
        let r = cell.borrow().unwrap();
        let info = &r.definitions[&f.get_block(id).unwrap().archetype_id];
        if info
            .process
            .as_ref()
            .is_some_and(|p| !p.take.iter().any(|i| i.archetype_id == key))
        {
            return Err("材料が違います");
        }
    }
    inventory::transfer(f, bag, inv, key, amount, deposit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finish_before_stopping() {
        let mut f = super::super::tests::world(IVec2::ONE, |_| {});
        place(&mut f, 0, IVec2::ZERO).unwrap();
        assert!(place(&mut f, 1, IVec2::ZERO).is_err());
        AutomationSystem::process(&mut f, 1).unwrap();
        enable(&mut f, IVec2::ZERO, false).unwrap();
        AutomationSystem::process(&mut f, 100).unwrap();
        let inv = f
            .get_block_inventory(target(&f, IVec2::ZERO).unwrap(), OUTPUT)
            .unwrap();
        assert_eq!(f.get_item_amount(inv, 0).unwrap(), 1);
        assert!(remove(&mut f, IVec2::ZERO).is_err());
        enable(&mut f, IVec2::ZERO, true).unwrap();
        AutomationSystem::process(&mut f, 24).unwrap();
        assert_eq!(f.get_item_amount(inv, 0).unwrap(), 2);
    }
}
