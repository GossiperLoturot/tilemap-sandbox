use glam::*;
use native_core as core;

use crate::addon::movement;

// resource

pub enum PlayerState {
    Wait,
    Move,
}

pub struct PlayerResource {
    current: Option<core::dataflow::EntityId>,
    input: Option<Vec2>,
    state: PlayerState,
    settings: PlayerSettings,
    reverse: bool,
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct PlayerSettings {
    pub spawn: [f32; 2],
    pub speed: f32,
}

impl PlayerResource {
    pub fn new(settings: PlayerSettings) -> Self {
        Self {
            current: Default::default(),
            input: Default::default(),
            state: PlayerState::Wait,
            settings,
            reverse: false,
        }
    }
}

impl core::dataflow::Resource for PlayerResource {}

// event handler

pub struct PlayerEventHandler;

impl core::dataflow::EventHandler<core::dataflow::EntityId> for PlayerEventHandler {
    fn on_insert(&self, dataflow: &mut core::dataflow::Dataflow, id: core::dataflow::EntityId) {
        let resource = dataflow.find_resources::<PlayerResource>().unwrap();
        let mut resource = resource
            .borrow_mut()
            .map_err(core::dataflow::DataflowError::from)
            .unwrap();

        if resource.current.is_some() {
            panic!("player is already exist.");
        }
        resource.current = Some(id);
    }

    fn on_remove(&self, dataflow: &mut core::dataflow::Dataflow, _id: core::dataflow::EntityId) {
        let resource = dataflow.find_resources::<PlayerResource>().unwrap();
        let mut resource = resource
            .borrow_mut()
            .map_err(core::dataflow::DataflowError::from)
            .unwrap();

        if resource.current.is_none() {
            panic!("player is already no exist.");
        }
        resource.current = None;
    }
}

// system

pub struct PlayerSystem;

impl PlayerSystem {
    pub fn current(flow: &core::dataflow::Dataflow) -> Option<core::dataflow::EntityId> {
        flow.find_resources::<PlayerResource>()
            .ok()?
            .borrow()
            .ok()?
            .current
    }

    pub fn location(flow: &core::dataflow::Dataflow) -> Option<Vec2> {
        Some(flow.get_entity(Self::current(flow)?).ok()?.coord)
    }

    pub fn process(
        dataflow: &mut core::dataflow::Dataflow,
        delta_secs: f32,
    ) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerResource>()?;
        let mut resource = resource
            .borrow_mut()
            .map_err(core::dataflow::DataflowError::from)?;

        let entity_id = resource.current.ok_or(PlayerError::NotFound)?;
        let mut entity = dataflow.get_entity(entity_id).unwrap().clone();

        if let Some(input) = resource.input.take() {
            let is_move = input.length_squared() > f32::EPSILON;

            if is_move {
                let destination = entity.coord + resource.settings.speed * input * delta_secs;
                let new_coord = movement::limit_movement(dataflow, &entity, destination);

                entity.coord = new_coord;

                if input.x < 0.0 {
                    resource.reverse = true;
                } else if input.x > 0.0 {
                    resource.reverse = false;
                }
            }

            match resource.state {
                PlayerState::Wait if is_move => {
                    entity.variant = 0b0010;
                    entity.tick = dataflow.get_tick() as u32;
                    resource.state = PlayerState::Move;
                }
                PlayerState::Move if !is_move => {
                    entity.variant = 0b0000;
                    entity.tick = dataflow.get_tick() as u32;
                    resource.state = PlayerState::Wait;
                }
                _ => {}
            }

            entity.variant = (entity.variant & 0b1111_1110)
                | if resource.reverse {
                    0b0000_0001
                } else {
                    0b0000_0000
                };
        }

        dataflow.move_entity(entity_id, entity.coord).unwrap();
        dataflow
            .modify_entity_variant(entity_id, entity.variant)
            .unwrap();
        dataflow.modify_entity_tick(entity_id, entity.tick).unwrap();

        Ok(())
    }

    pub fn queue_input(
        dataflow: &mut core::dataflow::Dataflow,
        input: Vec2,
    ) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerResource>()?;
        let mut resource = resource
            .borrow_mut()
            .map_err(core::dataflow::DataflowError::from)?;

        if resource.input.is_some() {
            return Err(PlayerError::AlreadyExist);
        }
        resource.input = Some(input);
        Ok(())
    }
}

// spawn mod

pub struct PlayerSpawnResource {
    archetype_id: u16,
    coord: Vec2,
}

impl core::dataflow::Resource for PlayerSpawnResource {}

impl PlayerSpawnResource {
    pub fn new(archetype_id: u16, coord: Vec2) -> Self {
        Self {
            archetype_id,
            coord,
        }
    }
}

pub struct PlayerSpawnSystem;

impl PlayerSpawnSystem {
    pub fn spawn(dataflow: &mut core::dataflow::Dataflow) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerSpawnResource>()?;
        let resource = resource
            .borrow()
            .map_err(core::dataflow::DataflowError::from)?;
        dataflow.insert_entity(core::dataflow::Entity {
            archetype_id: resource.archetype_id,
            coord: resource.coord,
            ..Default::default()
        })?;

        Ok(())
    }
}

// error handling

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerError {
    DataflowError(core::dataflow::DataflowError),
    AlreadyExist,
    NotFound,
}

impl std::fmt::Display for PlayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DataflowError(e) => e.fmt(f),
            Self::AlreadyExist => write!(f, "already exist error"),
            Self::NotFound => write!(f, "not found error"),
        }
    }
}

impl std::error::Error for PlayerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DataflowError(e) => Some(e),
            _ => None,
        }
    }
}

impl From<core::dataflow::DataflowError> for PlayerError {
    fn from(e: core::dataflow::DataflowError) -> Self {
        Self::DataflowError(e)
    }
}

#[cfg(test)]
mod tests {
    use glam::*;
    use native_core as core;

    use crate::addon::{inventory, player};

    #[test]
    fn player_inventory_on_respawn() {
        let mut flow = core::dataflow::Dataflow::new(core::dataflow::DataflowInfo {
            tile_field: core::dataflow::TileFieldInfo { tiles: vec![] },
            block_field: core::dataflow::BlockFieldInfo { blocks: vec![] },
            entity_field: core::dataflow::EntityFieldInfo {
                entities: vec![core::dataflow::EntityInfo {
                    display_name: String::new(),
                    description: String::new(),
                    hint_rect: core::Rect2::new(Vec2::ZERO, Vec2::ONE),
                    collision_rect: None,
                    y_sorting: false,
                }],
            },
            item_storage: core::dataflow::ItemStorageInfo {
                items: vec![core::dataflow::ItemInfo {
                    kind: core::dataflow::ItemKind::Solid,
                    display_name: String::new(),
                    description: String::new(),
                }],
                inventories: vec![core::dataflow::InventoryInfo {
                    kind: core::dataflow::ItemKind::Solid,
                    max_variety: 65536,
                    max_stack: 64,
                }],
            },
            event_handlers: core::dataflow::EventHandlers {
                tiles: vec![],
                blocks: vec![],
                entities: vec![std::rc::Rc::new(player::PlayerEventHandler)],
            },
        });
        flow.insert_resources(player::PlayerResource::new(player::PlayerSettings {
            spawn: [0.0; 2],
            speed: 2.0,
        }))
        .unwrap();
        flow.insert_resources(player::PlayerSpawnResource::new(0, Vec2::ZERO))
            .unwrap();
        flow.insert_resources(inventory::StartingItems(vec![core::dataflow::ItemStack {
            archetype_id: 0,
            amount: 3,
        }]))
        .unwrap();
        inventory::initialize(&mut flow).unwrap();
        let id = inventory::global(&flow).unwrap();
        assert_eq!(flow.get_item_amount(id, 0).unwrap(), 3);
        flow.insert_item(
            id,
            core::dataflow::ItemStack {
                archetype_id: 0,
                amount: 1,
            },
        )
        .unwrap();
        for _ in 0..2 {
            player::PlayerSpawnSystem::spawn(&mut flow).unwrap();
            let p = player::PlayerSystem::current(&flow).unwrap();
            assert!(flow.get_entity_inventory(p, 0).is_none());
            flow.remove_entity(p).unwrap();
            assert_eq!(inventory::global(&flow), Some(id));
            assert_eq!(flow.get_item_amount(id, 0).unwrap(), 4);
        }
    }
}
