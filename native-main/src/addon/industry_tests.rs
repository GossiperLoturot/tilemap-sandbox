use glam::*;
use native_core as core;

use crate::addon::{
    automation, content, crafting, equipment, industry, inventory, item_entity, logistics,
    movement, player,
};

fn world(size: IVec2, configure: impl FnOnce(&mut industry::AutomationResource)) -> core::dataflow::Dataflow {
    let (blocks, items, mut resource, inventories) =
        content::automation_test_content();
    configure(&mut resource);
    let equipment = resource
        .catalog()
        .iter()
        .map(|(id, _)| core::dataflow::ItemStack {
            archetype_id: resource.definitions()[id].item_id,
            amount: 1,
        })
        .collect::<Vec<_>>();
    let mut flow = core::dataflow::Dataflow::new(core::dataflow::DataflowInfo {
        tile_field: core::dataflow::TileFieldInfo { tiles: vec![] },
        entity_field: core::dataflow::EntityFieldInfo {
            entities: vec![
                core::dataflow::EntityInfo {
                    display_name: String::new(),
                    description: String::new(),
                    hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                    collision_rect: Some(core::Rect2::new(Vec2::splat(-0.25), Vec2::splat(0.25))),
                    y_sorting: false,
                },
                core::dataflow::EntityInfo {
                    display_name: String::new(),
                    description: String::new(),
                    hint_rect: core::Rect2::new(Vec2::splat(-0.3), Vec2::splat(0.3)),
                    collision_rect: None,
                    y_sorting: false,
                },
            ],
        },
        block_field: core::dataflow::BlockFieldInfo {
            blocks: blocks
                .iter()
                .enumerate()
                .map(|(index, name)| core::dataflow::BlockInfo {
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
        item_storage: core::dataflow::ItemStorageInfo {
            inventories,
            items: items
                .into_iter()
                .map(|name| core::dataflow::ItemInfo {
                    kind: core::dataflow::ItemKind::Solid,
                    display_name: name,
                    description: String::new(),
                })
                .collect(),
        },
        event_handlers: core::dataflow::EventHandlers {
            tiles: vec![],
            entities: vec![
                std::rc::Rc::new(player::PlayerEventHandler),
                std::rc::Rc::new(item_entity::ItemEntityEventHandler),
            ],
            blocks: blocks
                .iter()
                .map(|_| {
                    std::rc::Rc::new(industry::AutomationEventHandler)
                        as std::rc::Rc<dyn core::dataflow::EventHandler<core::dataflow::BlockId>>
                })
                .collect(),
        },
    });
    flow.insert_resources(resource).unwrap();
    flow.insert_resources(player::PlayerResource::new(player::PlayerSettings {
        spawn: [0.0, 3.0],
        speed: 2.0,
    }))
    .unwrap();
    flow.insert_resources(inventory::InventoryResource::new(vec![]))
        .unwrap();
    flow.insert_resources(item_entity::ItemEntityResource::new(
        1,
        item_entity::DropSettings {
            attraction_radius: 2.0,
            attraction_speed: 10.0,
            pickup_radius: 0.5,
        },
    ))
    .unwrap();
    let _player = flow
        .insert_entity(core::dataflow::Entity {
            coord: Vec2::new(0.0, 3.0),
            ..Default::default()
        })
        .unwrap();
    let bag = flow
        .insert_inventories(core::dataflow::InventoryOwner::Global, &[0])
        .unwrap()[0];
    for item in equipment {
        flow.insert_item(bag, item).unwrap();
    }
    flow
}

fn equipment_item(flow: &core::dataflow::Dataflow, kind: u16) -> u16 {
    flow.find_resources::<industry::AutomationResource>()
        .unwrap()
        .borrow()
        .unwrap()
        .definitions()[&kind]
        .item_id
}

fn place(flow: &mut core::dataflow::Dataflow, kind: u16, x: i32) -> core::dataflow::BlockId {
    flow.insert_block(core::dataflow::Block {
        coord: IVec2::new(x, 0),
        archetype_id: kind,
        ..Default::default()
    })
    .unwrap()
}

fn item(archetype_id: u16, amount: u32) -> core::dataflow::ItemStack {
    core::dataflow::ItemStack {
        archetype_id,
        amount,
    }
}

fn count(flow: &core::dataflow::Dataflow, id: core::dataflow::BlockId, kind: u16) -> u32 {
    flow.get_item_amount(flow.get_block_inventory(id, industry::INPUT).unwrap(), kind)
        .unwrap()
}

fn run(flow: &mut core::dataflow::Dataflow, ticks: u64) {
    automation::AutomationSystem::process(flow, ticks).unwrap();
}

#[test]
fn explicit_edges() {
    for step in [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y] {
        let mut f = world(IVec2::ONE, |_| {});
        let miner = place(&mut f, 0, 0);
        let chest = f
            .insert_block(core::dataflow::Block {
                archetype_id: 3,
                coord: step,
                ..Default::default()
            })
            .unwrap();
        run(&mut f, 24);
        assert_eq!(count(&f, chest, 0), 0);
        logistics::link(&mut f, vec![IVec2::ZERO, step]).unwrap();
        assert!(logistics::link(&mut f, vec![IVec2::ZERO, step]).is_err());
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
    logistics::link(&mut f, vec![IVec2::ZERO, IVec2::X]).unwrap();
    run(&mut f, 100);
    let delivered = inventory::amount(&f, 0);
    assert!(delivered > 0);
    equipment::remove(&mut f, IVec2::X).unwrap();
    assert_eq!(inventory::amount(&f, 0), delivered);
}

#[test]
fn slow_production_rotates_outputs() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    place(&mut f, 0, 0);
    let a = place(&mut f, 3, -1);
    let b = place(&mut f, 3, 1);
    for x in [-1, 1] {
        logistics::link(&mut f, vec![IVec2::ZERO, IVec2::X * x]).unwrap();
    }
    run(&mut f, 100);
    assert_eq!((count(&f, a, 0), count(&f, b, 0)), (2, 2));
}

#[test]
fn merge_backpressure_and_recovery() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    let chest = place(&mut f, 3, 0);
    let dest = f.get_block_inventory(chest, industry::INPUT).unwrap();
    f.insert_item(dest, item(0, 255)).unwrap();
    for x in [-1, 1] {
        place(&mut f, 0, x);
        logistics::link(&mut f, vec![IVec2::X * x, IVec2::ZERO]).unwrap();
    }
    run(&mut f, 30);
    assert_eq!(count(&f, chest, 0), 256);
    logistics::unlink(&mut f, 1).unwrap();
    logistics::unlink(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, 0).unwrap(), 1);
    assert_eq!(f.get_item_amount(base, belt).unwrap(), 2);
}

#[test]
fn crafting_inventory_and_machine_constraints() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    place(&mut f, 5, 0);
    let furnace = place(&mut f, 2, 1);
    f.insert_item(base, item(0, 6)).unwrap();
    f.insert_item(base, item(1, 1)).unwrap();
    let preview = crafting::plan(&f, 2);
    assert_eq!(preview.consumed, vec![item(0, 2), item(1, 1)]);
    let gear = preview.produced[0].archetype_id;
    f.insert_item(base, item(gear, 64)).unwrap();
    let version = f.get_inventory(base).unwrap().version;
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Full));
    assert_eq!(f.get_inventory(base).unwrap().version, version);
    assert_eq!(f.get_item_amount(base, 0).unwrap(), 6);
    f.remove_item(base, item(gear, 64)).unwrap();
    let input = f.get_block_inventory(furnace, industry::INPUT).unwrap();
    f.insert_item(input, item(0, 2)).unwrap();
    run(&mut f, 1);
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Machine));
    f.insert_item(base, item(1, 1)).unwrap();
    crafting::craft(&mut f, 2).unwrap();
    let spare = equipment_item(&f, 2);
    f.insert_item(base, item(spare, 1)).unwrap();
    place(&mut f, 2, 2);
    crafting::craft(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, gear).unwrap(), 2);
}

#[test]
fn recursive_cycle_and_surplus() {
    let mut f = world(IVec2::ONE, |r| {
        let give = r.recipes()[2].give.clone();
        r.recipes_mut()[1].take = give;
    });
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Cycle));
    let mut f = world(IVec2::ONE, |r| r.recipes_mut()[1].give[0].amount = 3);
    let base = inventory::global(&f).unwrap();
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    f.insert_item(base, item(0, 2)).unwrap();
    crafting::craft(&mut f, 2).unwrap();
    assert_eq!(f.get_item_amount(base, 1).unwrap(), 1);
}

#[test]
fn instant_craft() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    f.insert_item(base, item(0, 8)).unwrap();
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Machine));
    place(&mut f, 5, 0);
    place(&mut f, 2, 1);
    assert_eq!(crafting::craft(&mut f, 4), Err(crafting::Failure::Score));
    equipment::enable(&mut f, IVec2::X, false).unwrap();
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Machine));
    equipment::enable(&mut f, IVec2::X, true).unwrap();
    let v = f.get_inventory(base).unwrap().version;
    let preview = crafting::plan(&f, 2);
    assert_eq!(preview.score, 35);
    assert_eq!(preview.consumed, vec![item(0, 4)]);
    crafting::craft(&mut f, 2).unwrap();
    assert_eq!(f.get_inventory(base).unwrap().version, v + 1);
    assert_eq!(
        f.get_item_amount(base, preview.produced[0].archetype_id)
            .unwrap(),
        1
    );
    crafting::craft(&mut f, 2).unwrap();
    assert_eq!(crafting::craft(&mut f, 2), Err(crafting::Failure::Missing));
    assert_eq!(f.get_inventory(base).unwrap().version, v + 2);
}
#[test]
fn completed_line_requires_real_stock() {
    let mut f = world(IVec2::ONE, |_| {});
    let base = inventory::global(&f).unwrap();
    let belt = equipment_item(&f, 1);
    f.insert_item(base, item(belt, 1)).unwrap();
    for (x, kind) in [0, 2, 4, 5].into_iter().enumerate() {
        place(&mut f, kind, x as i32);
    }
    logistics::link(&mut f, vec![IVec2::X, IVec2::X * 2]).unwrap();
    assert!(crafting::craft(&mut f, 4).is_err());
    logistics::link(&mut f, vec![IVec2::ZERO, IVec2::X]).unwrap();
    assert_eq!(crafting::craft(&mut f, 1), Err(crafting::Failure::Auto));
    equipment::enable(&mut f, IVec2::ZERO, false).unwrap();
    assert_eq!(crafting::craft(&mut f, 1), Err(crafting::Failure::Missing));
    equipment::enable(&mut f, IVec2::ZERO, true).unwrap();
    assert_eq!(crafting::craft(&mut f, 4), Err(crafting::Failure::Missing));
    let miner = equipment_item(&f, 0);
    run(&mut f, 100);
    assert_eq!(f.get_item_amount(base, miner).unwrap(), 1);
    run(&mut f, 400);
    crafting::craft(&mut f, 4).unwrap();
    assert_eq!(f.get_item_amount(base, miner).unwrap(), 2);
}

#[test]
fn reject_invalid_definitions() {
    let flow = world(IVec2::ONE, |_| {});
    let cell = flow.find_resources::<industry::AutomationResource>().unwrap();
    let mut resource = cell.borrow_mut().unwrap();
    let info = resource.definitions_mut().get_mut(&2).unwrap();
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
    let [input, processing, output] = [industry::INPUT, industry::PROCESSING, industry::OUTPUT]
        .map(|slot| flow.get_block_inventory(id, slot).unwrap());
    flow.insert_item(input, item(0, 4)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(input, 0).unwrap(), 2);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
    flow.remove_item(input, item(0, 2)).unwrap();
    run(&mut flow, 46);
    assert_eq!(count(&flow, chest, 1), 0);
    assert_eq!(count(&flow, chest, 0), 0);
    equipment::enable(&mut flow, IVec2::X, false).unwrap();
    flow.insert_item(output, item(1, 64)).unwrap();
    run(&mut flow, 3);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);
    flow.remove_item(output, item(1, 1)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 0);
    assert_eq!(flow.get_item_amount(output, 1).unwrap(), 64);
    flow.remove_item(output, item(1, 64)).unwrap();
    equipment::remove(&mut flow, IVec2::ZERO).unwrap();
    assert_eq!(place(&mut flow, 0, 0), id);
    run(&mut flow, 24);
    let output = flow.get_block_inventory(id, 0).unwrap();
    assert!(flow.get_block_inventory(id, 1).is_none());
    assert_eq!(flow.get_item_amount(output, 0).unwrap(), 1);
    flow.remove_item(output, item(0, 1)).unwrap();
    equipment::remove(&mut flow, IVec2::ZERO).unwrap();
}

#[test]
fn missing_material_leaves_input_intact() {
    let mut flow = world(IVec2::ONE, |resource| {
        let info = resource.definitions_mut().get_mut(&2).unwrap();
        info.process.as_mut().unwrap().take.push(item(2, 1));
        assert!(info.is_valid(IVec2::ONE));
    });
    let id = place(&mut flow, 2, 0);
    let input = flow.get_block_inventory(id, industry::INPUT).unwrap();
    let processing = flow.get_block_inventory(id, industry::PROCESSING).unwrap();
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
    let cell = flow.find_resources::<industry::AutomationResource>().unwrap();
    assert!(!cell.borrow().unwrap().states().contains_key(&id));
}

#[test]
fn finish_before_stopping() {
    let mut flow = world(IVec2::ONE, |_| {});
    equipment::place(&mut flow, 0, IVec2::ZERO).unwrap();
    assert!(equipment::place(&mut flow, 1, IVec2::ZERO).is_err());
    automation::AutomationSystem::process(&mut flow, 1).unwrap();
    equipment::enable(&mut flow, IVec2::ZERO, false).unwrap();
    automation::AutomationSystem::process(&mut flow, 100).unwrap();
    let inventory_id = flow
        .get_block_inventory(industry::find_equipment(&flow, IVec2::ZERO).unwrap(), 0)
        .unwrap();
    assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 1);
    equipment::enable(&mut flow, IVec2::ZERO, true).unwrap();
    automation::AutomationSystem::process(&mut flow, 24).unwrap();
    assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 2);
}

#[test]
fn placement_consumes_stock_and_checks_collision() {
    let mut flow = world(IVec2::ONE, |_| {});
    let bag = inventory::global(&flow).unwrap();
    let miner = equipment_item(&flow, 0);
    let belt = equipment_item(&flow, 1);
    let player_cell = IVec2::new(0, 3);
    assert!(!equipment::can_place(&flow, 0, player_cell));
    assert!(equipment::place(&mut flow, 0, player_cell).is_err());
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);

    assert!(equipment::place(&mut flow, 1, player_cell).is_err());
    assert_eq!(flow.get_item_amount(bag, belt).unwrap(), 1);
    assert!(equipment::place(&mut flow, 1, IVec2::ZERO).is_err());

    equipment::place(&mut flow, 0, IVec2::ZERO).unwrap();
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
    equipment::remove(&mut flow, IVec2::ZERO).unwrap();
    let player = player::PlayerSystem::current(&flow).unwrap();
    flow.move_entity(player, Vec2::splat(0.5)).unwrap();
    item_entity::ItemEntitySystem::process(&mut flow, 0.1);
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 1);
    equipment::place(&mut flow, 0, IVec2::X).unwrap();
    assert_eq!(flow.get_item_amount(bag, miner).unwrap(), 0);
}

#[test]
fn solid_equipment_stops_fast_movement_and_belts_allow_crossing() {
    let mut flow = world(IVec2::ONE, |_| {});
    place(&mut flow, 0, 2);
    place(&mut flow, 1, 1);
    let mut player = flow
        .get_entity(player::PlayerSystem::current(&flow).unwrap())
        .unwrap()
        .clone();
    player.coord = Vec2::splat(0.5);
    assert_eq!(
        movement::limit_movement(&flow, &player, Vec2::new(1.5, 0.5)),
        Vec2::new(1.5, 0.5)
    );
    assert_eq!(
        movement::limit_movement(&flow, &player, Vec2::new(4.0, 0.5)),
        Vec2::new(1.75, 0.5)
    );
    player.coord = Vec2::new(1.75, 0.5);
    assert_eq!(
        movement::limit_movement(&flow, &player, Vec2::new(3.0, 1.5)),
        Vec2::new(1.75, 1.5)
    );
}

#[test]
fn dismantling_preserves_raw_materials_and_supports_partial_pickup() {
    let mut flow = world(IVec2::ONE, |_| {});
    let furnace = place(&mut flow, 2, 0);
    let chest = place(&mut flow, 3, 5);
    let [input, processing, output] = [industry::INPUT, industry::PROCESSING, industry::OUTPUT]
        .map(|slot| flow.get_block_inventory(furnace, slot).unwrap());
    flow.insert_item(input, item(0, 5)).unwrap();
    flow.insert_item(output, item(1, 6)).unwrap();
    run(&mut flow, 1);
    assert_eq!(flow.get_item_amount(processing, 0).unwrap(), 2);

    let drops = flow.find_resources::<item_entity::ItemEntityResource>().unwrap();
    let held = drops.borrow_mut().unwrap();
    assert!(equipment::remove(&mut flow, IVec2::ZERO).is_err());
    assert_eq!(flow.get_item_amount(input, 0).unwrap(), 3);
    assert!(held.is_empty());
    drop(held);
    equipment::remove(&mut flow, IVec2::ZERO).unwrap();
    assert!(flow.get_block(furnace).is_err());
    let furnace_item = equipment_item(&flow, 2);
    let bag = inventory::global(&flow).unwrap();
    assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 5);
    assert_eq!(flow.get_item_amount(bag, 1).unwrap(), 6);
    assert_eq!(flow.get_item_amount(bag, furnace_item).unwrap(), 2);
    let chest_input = flow.get_block_inventory(chest, industry::INPUT).unwrap();
    flow.insert_item(chest_input, item(0, 200)).unwrap();
    equipment::remove(&mut flow, IVec2::new(5, 0)).unwrap();
    let player = player::PlayerSystem::current(&flow).unwrap();
    let bag = inventory::global(&flow).unwrap();
    flow.move_entity(player, Vec2::new(5.5, 0.5)).unwrap();
    item_entity::ItemEntitySystem::process(&mut flow, 0.1);
    assert_eq!(flow.get_item_amount(bag, 0).unwrap(), 64);
    assert!(
        drops
            .borrow()
            .unwrap()
            .iter()
            .any(|(_, stack)| stack == item(0, 141))
    );
}

#[test]
fn manual_transfers_preserve_stock_and_reject_processing_slot() {
    let mut f = world(IVec2::ONE, |_| {});
    place(&mut f, 2, 0);
    let bag = inventory::global(&f).unwrap();
    f.insert_item(bag, item(0, 3)).unwrap();
    let before = inventory::amount(&f, 0);
    assert_eq!(
        inventory::transfer_equipment(&mut f, IVec2::ZERO, industry::INPUT, 0, 2, inventory::Direction::Deposit).unwrap(),
        2
    );
    assert_eq!(inventory::amount(&f, 0), before - 2);
    assert!(inventory::transfer_equipment(&mut f, IVec2::ZERO, industry::PROCESSING, 0, 1, inventory::Direction::Deposit).is_err());
    assert_eq!(
        inventory::transfer_equipment(&mut f, IVec2::ZERO, industry::INPUT, 0, 5, inventory::Direction::Withdraw).unwrap(),
        2
    );
    assert_eq!(inventory::amount(&f, 0), before);
}
