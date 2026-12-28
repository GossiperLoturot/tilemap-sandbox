use super::{AutomationSystem, industry::*};
use crate::addon::{ItemEntitySystem, PlayerSystem, equipment::*, inventory, logistics::*};
use native_core::{IVec2, dataflow::*};

use crate::addon::movement::limit_movement;
use crate::addon::{
    PlayerEventHandler, PlayerResource, PlayerSettings,
    item_entity::{DropSettings, ItemEntityEventHandler, ItemEntityResource},
};
use native_core::dataflow::Entity;
use native_core::dataflow::{
    BlockFieldInfo, BlockInfo, DataflowInfo, EntityFieldInfo, EntityInfo, EventHandlers, ItemInfo,
    ItemStorageInfo, TileFieldInfo,
};
use native_core::{self as core, Vec2};
use std::rc::Rc;

fn world(size: IVec2, configure: impl FnOnce(&mut AutomationResource)) -> Dataflow {
    let (blocks, items, mut resource, inventories) =
        crate::addon::content::automation_test_content();
    configure(&mut resource);
    let equipment = resource
        .catalog
        .iter()
        .map(|(id, _)| ItemStack {
            archetype_id: resource.definitions[id].item_id,
            amount: 1,
        })
        .collect::<Vec<_>>();
    let mut flow = Dataflow::new(DataflowInfo {
        tile_field: TileFieldInfo { tiles: vec![] },
        entity_field: EntityFieldInfo {
            entities: vec![
                EntityInfo {
                    display_name: String::new(),
                    description: String::new(),
                    hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                    collision_rect: Some(core::Rect2::new(Vec2::splat(-0.25), Vec2::splat(0.25))),
                    y_sorting: false,
                },
                EntityInfo {
                    display_name: String::new(),
                    description: String::new(),
                    hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                    collision_rect: None,
                    y_sorting: false,
                },
            ],
        },
        block_field: BlockFieldInfo {
            blocks: blocks
                .iter()
                .enumerate()
                .map(|(index, name)| BlockInfo {
                    display_name: name.to_string(),
                    description: String::new(),
                    size,
                    hint_rect: core::Rect2::new(Vec2::splat(-4.0), Vec2::splat(4.0)),
                    collision_rect: (index != 1)
                        .then(|| core::Rect2::new(Vec2::ZERO, size.as_vec2())),
                    y_sorting: false,
                })
                .collect(),
        },
        item_storage: ItemStorageInfo {
            inventories,
            items: items
                .into_iter()
                .map(|name| ItemInfo {
                    kind: native_core::dataflow::ItemKind::Solid,
                    display_name: name,
                    description: String::new(),
                })
                .collect(),
        },
        event_handlers: EventHandlers {
            tiles: vec![],
            entities: vec![Rc::new(PlayerEventHandler), Rc::new(ItemEntityEventHandler)],
            blocks: blocks
                .iter()
                .map(|_| Rc::new(AutomationEventHandler) as Rc<dyn EventHandler<BlockId>>)
                .collect(),
        },
    });
    flow.insert_resources(resource).unwrap();
    flow.insert_resources(PlayerResource::new(PlayerSettings {
        spawn: [0.0, 3.0],
        speed: 2.0,
    }))
    .unwrap();
    flow.insert_resources(crate::addon::inventory::InventoryResource::new(vec![]))
        .unwrap();
    flow.insert_resources(ItemEntityResource::new(
        1,
        DropSettings {
            attraction_radius: 2.0,
            attraction_speed: 10.0,
            pickup_radius: 0.5,
        },
    ))
    .unwrap();
    let _player = flow
        .insert_entity(Entity {
            coord: Vec2::new(0.0, 3.0),
            ..Default::default()
        })
        .unwrap();
    let bag = flow
        .insert_inventories(InventoryOwner::Global, &[0])
        .unwrap()[0];
    for item in equipment {
        flow.insert_item(bag, item).unwrap();
    }
    flow
}

fn equipment_item(flow: &Dataflow, kind: u16) -> u16 {
    flow.find_resources::<AutomationResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .definitions[&kind]
        .item_id
}

fn place(flow: &mut Dataflow, kind: u16, x: i32) -> BlockId {
    flow.insert_block(Block {
        coord: IVec2::new(x, 0),
        archetype_id: kind,
        ..Default::default()
    })
    .unwrap()
}

fn item(archetype_id: u16, amount: u32) -> ItemStack {
    ItemStack {
        archetype_id,
        amount,
    }
}

fn count(flow: &Dataflow, id: BlockId, kind: u16) -> u32 {
    flow.get_item_amount(flow.get_block_inventory(id, INPUT).unwrap(), kind)
        .unwrap()
}

fn run(flow: &mut Dataflow, ticks: u64) {
    AutomationSystem::process(flow, ticks).unwrap();
}

#[test]
fn explicit_edges() {
    for step in [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y] {
        let mut f = world(IVec2::ONE, |_| {});
        let miner = place(&mut f, 0, 0);
        let chest = f
            .insert_block(Block {
                archetype_id: 3,
                coord: step,
                ..Default::default()
            })
            .unwrap();
        run(&mut f, 24);
        assert_eq!(count(&f, chest, 0), 0);
        link(&mut f, vec![IVec2::ZERO, step]).unwrap();
        assert!(link(&mut f, vec![IVec2::ZERO, step]).is_err());
        run(&mut f, 12);
        assert_eq!(count(&f, chest, 0), 1);
        assert_eq!(
            f.get_item_amount(f.get_block_inventory(miner, 0).unwrap(), 0)
                .unwrap(),
            0
        );
    }
}

#[test]
fn standalone_inlet_delivers_to_shared_inventory() {
    let mut f = world(IVec2::ONE, |_| {});
    place(&mut f, 0, 0);
    place(&mut f, 4, 1);
    link(&mut f, vec![IVec2::ZERO, IVec2::X]).unwrap();
    run(&mut f, 100);
    let delivered = inventory::amount(&f, 0);
    assert!(delivered > 0);
    remove(&mut f, IVec2::X).unwrap();
    assert_eq!(inventory::amount(&f, 0), delivered);
}

#[test]
fn slow_production_rotates_outputs() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = crate::addon::inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    place(&mut f, 0, 0);
    let a = place(&mut f, 3, -1);
    let b = place(&mut f, 3, 1);
    for x in [-1, 1] {
        link(&mut f, vec![IVec2::ZERO, IVec2::X * x]).unwrap();
    }
    run(&mut f, 100);
    assert_eq!((count(&f, a, 0), count(&f, b, 0)), (2, 2));
}

#[test]
fn merge_backpressure_and_recovery() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = crate::addon::inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    let chest = place(&mut f, 3, 0);
    let dest = f.get_block_inventory(chest, INPUT).unwrap();
    f.insert_item(dest, item(0, 255)).unwrap();
    for x in [-1, 1] {
        place(&mut f, 0, x);
        link(&mut f, vec![IVec2::X * x, IVec2::ZERO]).unwrap();
    }
    run(&mut f, 30);
    assert_eq!(count(&f, chest, 0), 256);
    unlink(&mut f, 1).unwrap();
    unlink(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, 0).unwrap(), 1);
    assert_eq!(f.get_item_amount(base, belt).unwrap(), 2);
}

#[test]
fn crafting_inventory_and_machine_constraints() {
    use crate::addon::crafting::{Failure, craft, plan};
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    place(&mut f, 5, 0);
    let furnace = place(&mut f, 2, 1);
    f.insert_item(base, item(0, 6)).unwrap();
    f.insert_item(base, item(1, 1)).unwrap();
    let preview = plan(&f, 2);
    assert_eq!(preview.consumed, vec![item(0, 2), item(1, 1)]);
    let gear = preview.produced[0].archetype_id;
    f.insert_item(base, item(gear, 64)).unwrap();
    let version = f.get_inventory(base).unwrap().version;
    assert_eq!(craft(&mut f, 2), Err(Failure::Full));
    assert_eq!(f.get_inventory(base).unwrap().version, version);
    assert_eq!(f.get_item_amount(base, 0).unwrap(), 6);
    f.remove_item(base, item(gear, 64)).unwrap();
    let input = f.get_block_inventory(furnace, INPUT).unwrap();
    f.insert_item(input, item(0, 2)).unwrap();
    run(&mut f, 1);
    assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
    f.insert_item(base, item(1, 1)).unwrap();
    craft(&mut f, 2).unwrap();
    let spare = equipment_item(&f, 2);
    f.insert_item(base, item(spare, 1)).unwrap();
    place(&mut f, 2, 2);
    craft(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, gear).unwrap(), 2);
}

#[test]
fn recursive_cycle_and_surplus() {
    use crate::addon::crafting::{Failure, craft};
    let mut f = world(IVec2::ONE, |r| {
        r.recipes[1].take = r.recipes[2].give.clone();
    });
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    assert_eq!(craft(&mut f, 2), Err(Failure::Cycle));
    let mut f = world(IVec2::ONE, |r| r.recipes[1].give[0].amount = 3);
    let base = inventory::global(&f).unwrap();
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    f.insert_item(base, item(0, 2)).unwrap();
    craft(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, 1).unwrap(), 1);
}

#[test]
fn instant_craft() {
    use crate::addon::crafting::{Failure, craft, plan};
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    f.insert_item(base, item(0, 8)).unwrap();
    assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    assert_eq!(craft(&mut f, 4), Err(Failure::Score));
    enable(&mut f, IVec2::X, false).unwrap();
    assert_eq!(craft(&mut f, 2), Err(Failure::Machine));
    enable(&mut f, IVec2::X, true).unwrap();
    let v = f.get_inventory(base).unwrap().version;
    let preview = plan(&f, 2);
    assert_eq!(preview.score, 35);
    assert_eq!(preview.consumed, vec![item(0, 4)]);
    craft(&mut f, 2).unwrap();
    assert_eq!(f.get_inventory(base).unwrap().version, v + 1);
    assert_eq!(
        f.get_item_amount(base, preview.produced[0].archetype_id)
            .unwrap(),
        1
    );
    craft(&mut f, 2).unwrap();
    assert_eq!(craft(&mut f, 2), Err(Failure::Missing));
    assert_eq!(f.get_inventory(base).unwrap().version, v + 2);
}
#[test]
fn completed_line_requires_real_stock() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = crate::addon::inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    for (x, kind) in [0, 2, 4, 5].into_iter().enumerate() {
        place(&mut f, kind, x as i32);
    }
    link(&mut f, vec![IVec2::X, IVec2::X * 2]).unwrap();
    use crate::addon::crafting::{Failure, craft};
    assert!(craft(&mut f, 4).is_err());
    link(&mut f, vec![IVec2::ZERO, IVec2::X]).unwrap();
    assert_eq!(craft(&mut f, 1), Err(Failure::Auto));
    enable(&mut f, IVec2::ZERO, false).unwrap();
    assert_eq!(craft(&mut f, 1), Err(Failure::Missing));
    enable(&mut f, IVec2::ZERO, true).unwrap();
    assert_eq!(craft(&mut f, 4), Err(Failure::Missing));
    let miner = equipment_item(&f, 0);
    run(&mut f, 100);
    assert_eq!(f.get_item_amount(base, miner).unwrap(), 1);
    run(&mut f, 400);
    craft(&mut f, 4).unwrap();
    assert_eq!(f.get_item_amount(base, miner).unwrap(), 2);
}

#[test]
fn reject_invalid_definitions() {
    let flow = world(IVec2::ONE, |_| {});
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    let mut resource = cell.borrow_mut().unwrap();
    let info = resource.definitions.get_mut(&2).unwrap();
    info.rate = 0;
    assert!(!info.is_valid(IVec2::ONE));
    info.rate = 1;
    info.max_variety = 1;
    assert!(!info.is_valid(IVec2::ONE));
    info.max_variety = 2;
    assert!(info.is_valid(IVec2::ONE));
}

#[test]
fn processing_waits_for_output() {
    let mut flow = world(IVec2::ONE, |_| {});
    let id = place(&mut flow, 2, 0);
    let chest = place(&mut flow, 3, 1);
    let [input, processing, output] =
        [INPUT, PROCESSING, OUTPUT].map(|slot| flow.get_block_inventory(id, slot).unwrap());
    flow.insert_item(input, item(0, 4)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(input, 0).unwrap(), 2);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
    flow.remove_item(input, item(0, 2)).unwrap();
    run(&mut flow, 46);
    assert_eq!(count(&flow, chest, 1), 0);
    assert_eq!(count(&flow, chest, 0), 0);
    enable(&mut flow, IVec2::X, false).unwrap();
    flow.insert_item(output, item(1, 64)).unwrap();
    run(&mut flow, 3);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
    flow.remove_item(output, item(1, 1)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 0);
    assert_eq!(flow.get_item_amount(output, 1).unwrap(), 64);
    flow.remove_item(output, item(1, 64)).unwrap();
    remove(&mut flow, IVec2::ZERO).unwrap();
    assert_eq!(place(&mut flow, 0, 0), id);
    run(&mut flow, 24);
    let output = flow.get_block_inventory(id, 0).unwrap();
    assert!(flow.get_block_inventory(id, 1).is_none());
    assert_eq!(flow.get_item_amount(output, 0).unwrap(), 1);
    flow.remove_item(output, item(0, 1)).unwrap();
    remove(&mut flow, IVec2::ZERO).unwrap();
}

#[test]
fn missing_material_leaves_input_intact() {
    let mut flow = world(IVec2::ONE, |resource| {
        let info = resource.definitions.get_mut(&2).unwrap();
        info.process.as_mut().unwrap().take.push(item(2, 1));
        assert!(info.is_valid(IVec2::ONE));
    });
    let id = place(&mut flow, 2, 0);
    let input = flow.get_block_inventory(id, INPUT).unwrap();
    let processing = flow.get_block_inventory(id, PROCESSING).unwrap();
    flow.insert_item(input, item(0, 2)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(input, 0).unwrap(), 2);
    assert!(flow.get_inventory(processing).unwrap().stacks.is_empty());
    flow.insert_item(input, item(2, 1)).unwrap();
    run(&mut flow, 1);
    assert!(flow.get_inventory(input).unwrap().stacks.is_empty());
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
    assert_eq!(flow.get_item_amount(processing, 2).unwrap(), 1);

    flow.remove_block(id).unwrap();
    assert!(flow.get_inventory(processing).is_err());
    let cell = flow.find_resources::<AutomationResource>().unwrap();
    assert!(!cell.borrow().unwrap().states.contains_key(&id));
}

#[test]
fn finish_before_stopping() {
    let mut flow = world(IVec2::ONE, |_| {});
    crate::addon::equipment::place(&mut flow, 0, IVec2::ZERO).unwrap();
    assert!(crate::addon::equipment::place(&mut flow, 1, IVec2::ZERO).is_err());
    AutomationSystem::process(&mut flow, 1).unwrap();
    enable(&mut flow, IVec2::ZERO, false).unwrap();
    AutomationSystem::process(&mut flow, 100).unwrap();
    let inventory_id = flow
        .get_block_inventory(find_equipment(&flow, IVec2::ZERO).unwrap(), 0)
        .unwrap();
    assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 1);
    enable(&mut flow, IVec2::ZERO, true).unwrap();
    AutomationSystem::process(&mut flow, 24).unwrap();
    assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 2);
}

#[test]
fn placement_consumes_stock_and_checks_collision() {
    let mut flow = world(IVec2::ONE, |_| {});
    let bag = crate::addon::inventory::global(&flow).unwrap();
    let miner = equipment_item(&flow, 0);
    let belt = equipment_item(&flow, 1);
    let player_cell = IVec2::new(0, 3);
    assert!(!can_place(&flow, 0, player_cell));
    assert!(crate::addon::equipment::place(&mut flow, 0, player_cell).is_err());
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);

    assert!(crate::addon::equipment::place(&mut flow, 1, player_cell).is_err());
    assert_eq!(flow.get_item_amount(bag, belt).unwrap(), 1);
    assert!(crate::addon::equipment::place(&mut flow, 1, IVec2::ZERO).is_err());

    crate::addon::equipment::place(&mut flow, 0, IVec2::ZERO).unwrap();
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
    remove(&mut flow, IVec2::ZERO).unwrap();
    let player = PlayerSystem::current(&flow).unwrap();
    flow.move_entity(player, Vec2::splat(0.5)).unwrap();
    ItemEntitySystem::process(&mut flow, 0.1);
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);
    crate::addon::equipment::place(&mut flow, 0, IVec2::X).unwrap();
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
}

#[test]
fn solid_equipment_stops_fast_movement_and_belts_allow_crossing() {
    let mut flow = world(IVec2::ONE, |_| {});
    place(&mut flow, 0, 2);
    place(&mut flow, 1, 1);
    let mut player = flow
        .get_entity(PlayerSystem::current(&flow).unwrap())
        .unwrap()
        .clone();
    player.coord = Vec2::splat(0.5);
    assert_eq!(
        limit_movement(&flow, &player, Vec2::new(1.5, 0.5)),
        Vec2::new(1.5, 0.5)
    );
    assert_eq!(
        limit_movement(&flow, &player, Vec2::new(4.0, 0.5)),
        Vec2::new(1.75, 0.5)
    );
    player.coord = Vec2::new(1.75, 0.5);
    assert_eq!(
        limit_movement(&flow, &player, Vec2::new(3.0, 1.5)),
        Vec2::new(1.75, 1.5)
    );
}

#[test]
fn dismantling_preserves_raw_materials_and_supports_partial_pickup() {
    let mut flow = world(IVec2::ONE, |_| {});
    let furnace = place(&mut flow, 2, 0);
    let chest = place(&mut flow, 3, 5);
    let [input, processing, output] =
        [INPUT, PROCESSING, OUTPUT].map(|slot| flow.get_block_inventory(furnace, slot).unwrap());
    flow.insert_item(input, item(0, 5)).unwrap();
    flow.insert_item(output, item(1, 6)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);

    let drops = flow.find_resources::<ItemEntityResource>().unwrap();
    let held = drops.borrow_mut().unwrap();
    assert!(remove(&mut flow, IVec2::ZERO).is_err());
    assert_eq!(flow.get_item_amount(input, 0).unwrap(), 3);
    assert!(held.drops.is_empty());
    drop(held);
    remove(&mut flow, IVec2::ZERO).unwrap();
    assert!(flow.get_block(furnace).is_err());
    let furnace_item = equipment_item(&flow, 2);
    let bag = crate::addon::inventory::global(&flow).unwrap();
    assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 5);
    assert_eq!(flow.get_item_amount(bag, 1).unwrap(), 6);
    assert_eq!(flow.get_item_amount(bag, furnace_item).unwrap(), 2);
    let chest_input = flow.get_block_inventory(chest, INPUT).unwrap();
    flow.insert_item(chest_input, item(0, 200)).unwrap();
    remove(&mut flow, IVec2::new(5, 0)).unwrap();
    let player = PlayerSystem::current(&flow).unwrap();
    let bag = crate::addon::inventory::global(&flow).unwrap();
    flow.move_entity(player, Vec2::new(5.5, 0.5)).unwrap();
    ItemEntitySystem::process(&mut flow, 0.1);
    assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 64);
    assert!(
        drops
            .borrow()
            .unwrap()
            .drops
            .values()
            .any(|stack| *stack == item(0, 141))
    );
}

#[test]
fn manual_transfers_preserve_stock_and_reject_processing_slot() {
    use inventory::{Direction::*, transfer_equipment};
    let mut f = world(IVec2::ONE, |_| {});
    place(&mut f, 2, 0);
    let bag = inventory::global(&f).unwrap();
    f.insert_item(bag, item(0, 3)).unwrap();
    let before = inventory::amount(&f, 0);
    assert_eq!(
        transfer_equipment(&mut f, IVec2::ZERO, INPUT, 0, 2, Deposit).unwrap(),
        2
    );
    assert_eq!(inventory::amount(&f, 0), before - 2);
    assert!(transfer_equipment(&mut f, IVec2::ZERO, PROCESSING, 0, 1, Deposit).is_err());
    assert_eq!(
        transfer_equipment(&mut f, IVec2::ZERO, INPUT, 0, 5, Withdraw).unwrap(),
        2
    );
    assert_eq!(inventory::amount(&f, 0), before);
}
