use glam::*;
use native_core::*;

// resource

pub enum PlayerState {
    Wait,
    Move,
}

pub struct PlayerResource {
    current: Option<dataflow::EntityId>,
    input: Option<Vec2>,
    state: PlayerState,
    settings: PlayerSettings,
    reverse: bool,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlayerSettings {
    pub spawn: [f32; 2],
    pub speed: f32,
    pub max_variety: u32,
    pub max_stack: u32,
}

impl PlayerResource {
    pub(super) fn new(settings: PlayerSettings) -> Self {
        Self {
            current: Default::default(),
            input: Default::default(),
            state: PlayerState::Wait,
            settings,
            reverse: false,
        }
    }
}

impl dataflow::Resource for PlayerResource {}

// event handler

pub struct PlayerEventHandler;

impl dataflow::EventHandler<dataflow::EntityId> for PlayerEventHandler {
    fn on_insert(&self, dataflow: &mut dataflow::Dataflow, id: dataflow::EntityId) {
        let resource = dataflow.find_resources::<PlayerResource>().unwrap();
        let mut resource = resource.borrow_mut().map_err(dataflow::DataflowError::from).unwrap();

        if resource.current.is_some() {
            panic!("player is already exist.");
        }
        resource.current = Some(id);

        dataflow.insert_inventory(dataflow::Inventory {
            owner: dataflow::InventoryOwner::Entity(id, 0),
            max_variety: resource.settings.max_variety,
            max_stack: resource.settings.max_stack,
        }).unwrap();
    }

    fn on_remove(&self, dataflow: &mut dataflow::Dataflow, _id: dataflow::EntityId) {
        let resource = dataflow.find_resources::<PlayerResource>().unwrap();
        let mut resource = resource.borrow_mut().map_err(dataflow::DataflowError::from).unwrap();

        if resource.current.is_none() {
            panic!("player is already no exist.");
        }
        resource.current = None;
    }
}

// system

pub struct PlayerSystem;

impl PlayerSystem {
    pub fn current(flow: &dataflow::Dataflow) -> Option<dataflow::EntityId> {
        flow.find_resources::<PlayerResource>().ok()?.borrow().ok()?.current
    }

    pub fn location(flow: &dataflow::Dataflow) -> Option<Vec2> {
        Some(flow.get_entity(Self::current(flow)?).ok()?.coord)
    }

    pub fn inventory(flow: &dataflow::Dataflow) -> Option<dataflow::InventoryId> {
        flow.get_entity_inventory(Self::current(flow)?, 0)
    }

    pub fn process(dataflow: &mut dataflow::Dataflow, delta_secs: f32) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerResource>()?;
        let mut resource = resource.borrow_mut().map_err(dataflow::DataflowError::from)?;

        let entity_id = resource.current.ok_or(PlayerError::NotFound)?;
        let mut entity = dataflow.get_entity(entity_id).unwrap().clone();

        if let Some(input) = resource.input.take() {
            let is_move = input.length_squared() > f32::EPSILON;

            if is_move {
                let destination = entity.coord + resource.settings.speed * input * delta_secs;
                let new_coord = super::movement::limit_movement(dataflow, &entity, destination);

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

            entity.variant = (entity.variant & 0b1111_1110) | if resource.reverse { 0b0000_0001 } else { 0b0000_0000 };
        }

        dataflow.move_entity(entity_id, entity.coord).unwrap();
        dataflow.modify_entity_variant(entity_id, entity.variant).unwrap();
        dataflow.modify_entity_tick(entity_id, entity.tick).unwrap();

        Ok(())
    }

    pub fn queue_input(dataflow: &mut dataflow::Dataflow, input: Vec2) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerResource>()?;
        let mut resource = resource.borrow_mut().map_err(dataflow::DataflowError::from)?;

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
    starting_items: Vec<dataflow::Item>,
}

impl dataflow::Resource for PlayerSpawnResource {}

impl PlayerSpawnResource {
    pub(super) fn new(archetype_id: u16, coord: Vec2, starting_items: Vec<dataflow::Item>) -> Self {
        Self { archetype_id, coord, starting_items }
    }
}

pub struct PlayerSpawnSystem;

impl PlayerSpawnSystem {
    pub fn spawn(dataflow: &mut dataflow::Dataflow) -> Result<(), PlayerError> {
        let resource = dataflow.find_resources::<PlayerSpawnResource>()?;
        let mut resource = resource.borrow_mut().map_err(dataflow::DataflowError::from)?;

        let id = dataflow.insert_entity(dataflow::Entity {
            archetype_id: resource.archetype_id,
            coord: resource.coord,
            ..Default::default()
        })?;
        if dataflow.base().is_none() {
            dataflow.insert_inventory(dataflow::Inventory {
                owner: dataflow::InventoryOwner::Base, max_variety: 65536, max_stack: 64,
            })?;
        }
        if !resource.starting_items.is_empty() {
            let inventory_id = dataflow.base().unwrap();
            let changes = resource.starting_items.iter().copied()
                .map(|item| dataflow::ItemChange::Insert { inventory_id, item })
                .collect::<Vec<_>>();
            if let Err(error) = dataflow.apply_item_changes(&changes) {
                dataflow.remove_entity(id).expect("undo failed player spawn");
                return Err(error.into());
            }
            resource.starting_items.clear();
        }

        Ok(())
    }
}

// error handling

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerError {
    DataflowError(dataflow::DataflowError),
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

impl From<dataflow::DataflowError> for PlayerError {
    fn from(e: dataflow::DataflowError) -> Self {
        Self::DataflowError(e)
    }
}

#[cfg(test)]
mod tests {
    use super::{PlayerEventHandler, PlayerResource, PlayerSettings, PlayerSpawnResource, PlayerSpawnSystem, PlayerSystem};
    use native_core::{dataflow::*, Rect2, Vec2};

    #[test]
    fn player_inventory_on_respawn() {
        let mut flow = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            block_field: BlockFieldInfo { blocks: vec![] },
            entity_field: EntityFieldInfo { entities: vec![EntityInfo {
                display_name: String::new(),
                description: String::new(),
                hint_rect: Rect2::new(Vec2::ZERO, Vec2::ONE),
                collision_rect: None,
                y_sorting: false,
            }] },
            item_storage: ItemStorageInfo { items: vec![ItemInfo {
                display_name: String::new(),
                description: String::new(),
            }] },
            event_handlers: EventHandlers {
                tiles: vec![],
                blocks: vec![],
                entities: vec![std::rc::Rc::new(PlayerEventHandler)],
            },
        });
        flow.insert_resources(PlayerResource::new(PlayerSettings { spawn: [0.0; 2], speed: 2.0, max_variety: 32, max_stack: 64 })).unwrap();

        flow.insert_resources(PlayerSpawnResource::new(0, Vec2::ZERO, vec![Item { archetype_id: 0, amount: 3 }])).unwrap();
        PlayerSpawnSystem::spawn(&mut flow).unwrap();
        let player = PlayerSystem::current(&flow).unwrap();
        let inventory_id = flow.get_entity_inventory(player, 0).unwrap();
        assert_eq!(flow.get_item_amount(flow.base().unwrap(), 0).unwrap(), 3);
        flow.insert_item(inventory_id, Item { archetype_id: 0, amount: 1 }).unwrap();
        flow.remove_entity(player).unwrap();
        assert!(flow.get_inventory(inventory_id).is_err());
        assert_eq!(flow.get_item_amount(flow.base().unwrap(), 0).unwrap(), 3);

        PlayerSpawnSystem::spawn(&mut flow).unwrap();
        let player = PlayerSystem::current(&flow).unwrap();
        let inventory_id = flow.get_entity_inventory(player, 0).unwrap();
        assert_eq!(flow.get_item_amount(inventory_id, 0).unwrap(), 0);
    }
}
