use glam::*;

use crate::geom::*;

pub use block::*;
pub use entity::*;
pub use item::*;
pub use resource::*;
pub use tile::*;
pub use time::*;

mod block;
mod entity;
mod item;
mod resource;
mod tile;
mod time;

// event handling

pub trait EventHandler<Id> {
    fn can_remove(&self, _dataflow: &Dataflow, _id: Id) -> bool { true }
    fn on_insert(&self, _: &mut Dataflow, _: Id) {}
    fn on_remove(&self, _: &mut Dataflow, _: Id) {}
}

impl<Id> EventHandler<Id> for () {}

pub struct EventHandlers {
    pub tiles: Vec<std::rc::Rc<dyn EventHandler<TileId>>>,
    pub blocks: Vec<std::rc::Rc<dyn EventHandler<BlockId>>>,
    pub entities: Vec<std::rc::Rc<dyn EventHandler<EntityId>>>,
}

// dataflow

pub struct DataflowInfo {
    pub tile_field: TileFieldInfo,
    pub block_field: BlockFieldInfo,
    pub entity_field: EntityFieldInfo,
    pub item_storage: ItemStorageInfo,
    pub event_handlers: EventHandlers,
}

pub struct Dataflow {
    time_storage: TimeStorage,

    // structured data storage
    tile_field: TileField,
    block_field: BlockField,
    entity_field: EntityField,
    item_storage: ItemStorage,
    event_handlers: EventHandlers,

    // external data storage
    resource_storage: ResourceStorage,
}

impl Dataflow {
    pub fn new(info: DataflowInfo) -> Self {
        Self {
            time_storage: TimeStorage::new(),

            tile_field: TileField::new(info.tile_field),
            block_field: BlockField::new(info.block_field),
            entity_field: EntityField::new(info.entity_field),
            item_storage: ItemStorage::new(info.item_storage),
            event_handlers: info.event_handlers,

            resource_storage: ResourceStorage::new(),
        }
    }

    // time

    #[inline]
    pub fn tick_per_secs(&self) -> u64 {
        self.time_storage.get_tick_per_secs()
    }

    #[inline]
    pub fn get_tick(&self) -> u64 {
        self.time_storage.get_tick()
    }

    #[inline]
    pub fn process(&mut self, delta_secs: f32) {
        self.time_storage.process(delta_secs);
    }

    // tile

    #[inline]
    pub fn insert_tile(&mut self, tile: Tile) -> Result<TileId, DataflowError> {
        let archetype_id = tile.archetype_id;
        let tile_id = self.tile_field.insert(tile)?;
        let handler = self.event_handlers.tiles.get(archetype_id as usize).unwrap().clone();
        handler.on_insert(self, tile_id);
        Ok(tile_id)
    }

    pub fn remove_tile(&mut self, tile_id: TileId) -> Result<Tile, DataflowError> {
        let kind = self.get_tile(tile_id)?.archetype_id;
        if !self.event_handlers.tiles[kind as usize].can_remove(self, tile_id) {
            return Err(DataflowError::RemovalDenied);
        }
        let tile = self.tile_field.remove(tile_id)?;
        let handler = self.event_handlers.tiles.get(tile.archetype_id as usize).unwrap().clone();
        handler.on_remove(self, tile_id);
        Ok(tile)
    }

    #[inline]
    pub fn modify_tile_variant(&mut self, tile_id: TileId, variant: u16) -> Result<(), DataflowError> {
        self.tile_field.modify_variant(tile_id, variant)?;
        Ok(())
    }

    #[inline]
    pub fn modify_tile_tick(&mut self, tile_id: TileId, tick: u32) -> Result<(), DataflowError> {
        self.tile_field.modify_tick(tile_id, tick)?;
        Ok(())
    }

    #[inline]
    pub fn move_tile(&mut self, tile_id: TileId, new_coord: IVec2) -> Result<(), DataflowError> {
        self.tile_field.r#move(tile_id, new_coord)?;
        Ok(())
    }

    #[inline]
    pub fn get_tile(&self, tile_key: TileId) -> Result<&Tile, DataflowError> {
        let tile_id = self.tile_field.get(tile_key)?;
        Ok(tile_id)
    }

    #[inline]
    pub fn find_tile_page_coord(point: Vec2) -> IVec2 {
        TileField::find_page_coord(point)
    }

    #[inline]
    pub fn get_tile_page(&self, page_coord: IVec2) -> Result<&TilePage, DataflowError> {
        let page = self.tile_field.get_page(page_coord)?;
        Ok(page)
    }

    #[inline]
    pub fn get_tile_archetype(&self, archetype_id: u16) -> Result<&TileArchetype, DataflowError> {
        let archetype = self.tile_field.get_archetype(archetype_id)?;
        Ok(archetype)
    }

    // tile spatial features

    #[inline]
    pub fn find_tile_with_point(&self, point: IVec2) -> Option<&TileId> {
        self.tile_field.find_with_point(point)
    }

    #[inline]
    pub fn find_tile_with_rect(&self, rect: IRect2) -> impl Iterator<Item = &TileId> {
        self.tile_field.find_with_rect(rect)
    }

    // tile collision features

    #[inline]
    pub fn find_tile_with_collision_point(&self, coord: Vec2) -> impl Iterator<Item = &TileId> {
        self.tile_field.find_with_collision_point(coord)
    }

    #[inline]
    pub fn find_tile_with_collision_rect(&self, rect: Rect2) -> impl Iterator<Item = &TileId> {
        self.tile_field.find_with_collision_rect(rect)
    }

    // block

    #[inline]
    pub fn insert_block(&mut self, block: Block) -> Result<BlockId, DataflowError> {
        let archetype_id = block.archetype_id;
        let block_id = self.block_field.insert(block)?;
        let handler = self.event_handlers.blocks.get(archetype_id as usize).unwrap().clone();
        handler.on_insert(self, block_id);
        Ok(block_id)
    }

    #[inline]
    pub fn remove_block(&mut self, block_id: BlockId) -> Result<Block, DataflowError> {
        let kind = usize::from(self.block_field.get(block_id)?.archetype_id);
        let handler = self.event_handlers.blocks[kind].clone();
        if !handler.can_remove(self, block_id) {
            return Err(DataflowError::RemovalDenied);
        }
        self.item_storage.remove_owned(item::Owner::Block(block_id))?;
        let block = self.block_field.remove(block_id)?;
        handler.on_remove(self, block_id);
        Ok(block)
    }

    #[inline]
    pub fn modify_block_variant(&mut self, block_id: BlockId, variant: u16) -> Result<(), DataflowError> {
        self.block_field.modify_variant(block_id, variant)?;
        Ok(())
    }

    #[inline]
    pub fn modify_block_tick(&mut self, block_id: BlockId, tick: u32) -> Result<(), DataflowError> {
        self.block_field.modify_tick(block_id, tick)?;
        Ok(())
    }

    #[inline]
    pub fn move_block(&mut self, block_id: BlockId, new_coord: IVec2) -> Result<(), DataflowError> {
        self.block_field.r#move(block_id, new_coord)?;
        Ok(())
    }

    #[inline]
    pub fn get_block(&self, block_id: BlockId) -> Result<&Block, DataflowError> {
        let block = self.block_field.get(block_id)?;
        Ok(block)
    }

    #[inline]
    pub fn find_block_page_coord(point: Vec2) -> IVec2 {
        BlockField::find_page_coord(point)
    }

    #[inline]
    pub fn get_block_page(&self, page_coord: IVec2) -> Result<&BlockPage, DataflowError> {
        let page = self.block_field.get_page(page_coord)?;
        Ok(page)
    }

    #[inline]
    pub fn get_block_archetype(&self, archetype_id: u16) -> Result<&BlockArchetype, DataflowError> {
        let archetype = self.block_field.get_archetype(archetype_id)?;
        Ok(archetype)
    }

    // block spatial features

    #[inline]
    pub fn find_block_with_point(&self, point: IVec2) -> Option<&BlockId> {
        self.block_field.find_with_point(point)
    }

    #[inline]
    pub fn find_block_with_rect(&self, rect: IRect2) -> impl Iterator<Item = &BlockId> {
        self.block_field.find_with_rect(rect)
    }

    // block collision features

    #[inline]
    pub fn find_block_collision_point(&self, point: Vec2) -> impl Iterator<Item = &BlockId> {
        self.block_field.find_with_collision_point(point)
    }

    #[inline]
    pub fn find_block_with_collision_rect(&self, rect: Rect2) -> impl Iterator<Item = &BlockId> {
        self.block_field.find_with_collision_rect(rect)
    }

    // block hint features

    #[inline]
    pub fn find_block_with_hint_point(&self, point: Vec2) -> impl Iterator<Item = &BlockId> {
        self.block_field.find_with_hint_point(point)
    }

    #[inline]
    pub fn find_block_with_hint_rect(&self, rect: Rect2) -> impl Iterator<Item = &BlockId> {
        self.block_field.find_with_hint_rect(rect)
    }

    // entity

    #[inline]
    pub fn insert_entity(&mut self, entity: Entity) -> Result<EntityId, DataflowError> {
        let archetype_id = entity.archetype_id;
        let entity_id = self.entity_field.insert(entity)?;
        let handler = self.event_handlers.entities.get(archetype_id as usize).unwrap().clone();
        handler.on_insert(self, entity_id);
        Ok(entity_id)
    }

    #[inline]
    pub fn remove_entity(&mut self, entity_id: EntityId) -> Result<Entity, DataflowError> {
        let kind = usize::from(self.entity_field.get(entity_id)?.archetype_id);
        let handler = self.event_handlers.entities[kind].clone();
        if !handler.can_remove(self, entity_id) {
            return Err(DataflowError::RemovalDenied);
        }
        self.item_storage.remove_owned(item::Owner::Entity(entity_id))?;
        let entity = self.entity_field.remove(entity_id)?;
        handler.on_remove(self, entity_id);
        Ok(entity)
    }

    #[inline]
    pub fn modify_entity_variant(&mut self, entity_id: EntityId, variant: u16) -> Result<(), DataflowError> {
        self.entity_field.modify_variant(entity_id, variant)?;
        Ok(())
    }

    #[inline]
    pub fn modify_entity_tick(&mut self, entity_id: EntityId, tick: u32) -> Result<(), DataflowError> {
        self.entity_field.modify_tick(entity_id, tick)?;
        Ok(())
    }

    #[inline]
    pub fn move_entity(&mut self, entity_id: EntityId, new_coord: Vec2) -> Result<(), DataflowError> {
        self.entity_field.r#move(entity_id, new_coord)?;
        Ok(())
    }

    #[inline]
    pub fn get_entity(&self, entity_id: EntityId) -> Result<&Entity, DataflowError> {
        let entity = self.entity_field.get(entity_id)?;
        Ok(entity)
    }

    #[inline]
    pub fn find_entity_page_coord(&self, point: Vec2) -> IVec2 {
        EntityField::find_page_coord(point)
    }

    #[inline]
    pub fn get_entity_page(&self, page_coord: IVec2) -> Result<&EntityPage, DataflowError> {
        let chunk = self.entity_field.get_page(page_coord)?;
        Ok(chunk)
    }

    #[inline]
    pub fn get_entity_archetype(&self, archetype_id: u16) -> Result<&EntityArchetype, DataflowError> {
        let archetype = self.entity_field.get_archetype(archetype_id)?;
        Ok(archetype)
    }

    // entity collision features

    #[inline]
    pub fn find_entity_with_collision_point(&self, point: Vec2) -> impl Iterator<Item = &EntityId> {
        self.entity_field.find_with_collision_point(point)
    }

    #[inline]
    pub fn find_entity_with_collision_rect(&self, rect: Rect2) -> impl Iterator<Item = &EntityId> {
        self.entity_field.find_with_collision_rect(rect)
    }

    // entity hint features

    #[inline]
    pub fn find_entity_with_hint_point(&self, point: Vec2) -> impl Iterator<Item = &EntityId> {
        self.entity_field.find_with_hint_point(point)
    }

    #[inline]
    pub fn find_entity_with_hint_rect(&self, rect: Rect2) -> impl Iterator<Item = &EntityId> {
        self.entity_field.find_with_hint_rect(rect)
    }

    // item

    #[inline]
    pub fn insert_inventory(&mut self, inventory: Inventory) -> Result<InventoryId, DataflowError> {
        match inventory.owner {
            InventoryOwner::Base => {}
            InventoryOwner::Block(id, _) => { self.get_block(id)?; }
            InventoryOwner::Entity(id, _) => { self.get_entity(id)?; }
        }
        let inventory_id = self.item_storage.insert_inventory(inventory)?;
        Ok(inventory_id)
    }

    #[inline]
    pub fn base(&self) -> Option<InventoryId> { self.item_storage.base() }

    pub fn resize_base(&mut self, limit: u32) -> Result<(), DataflowError> {
        Ok(self.item_storage.resize_base(limit)?)
    }

    pub fn get_block_inventory(&self, block_id: BlockId, slot: u16) -> Option<InventoryId> {
        self.item_storage.get_block_inventory(block_id, slot)
    }

    #[inline]
    pub fn get_entity_inventory(&self, entity_id: EntityId, slot: u16) -> Option<InventoryId> {
        self.item_storage.get_entity_inventory(entity_id, slot)
    }

    #[inline]
    pub fn get_inventory(&self, inventory_id: InventoryId) -> Result<&Inventory, DataflowError> {
        let inventory = self.item_storage.get_inventory(inventory_id)?;
        Ok(inventory)
    }

    #[inline]
    pub fn get_item_page(&self, inventory_id: InventoryId) -> Result<&ItemPage, DataflowError> {
        let page = self.item_storage.get_page(inventory_id)?;
        Ok(page)
    }

    #[inline]
    pub fn get_item_archetype(&self, archetype_id: u16) -> Result<&ItemArchetype, DataflowError> {
        let archetype = self.item_storage.get_archetype(archetype_id)?;
        Ok(archetype)
    }

    #[inline]
    pub fn get_item_amount(&self, inventory_id: InventoryId, archetype_id: u16) -> Result<u32, DataflowError> {
        let amount = self.item_storage.get_amount(inventory_id, archetype_id)?;
        Ok(amount)
    }

    #[inline]
    pub fn get_item_capacity(&self, inventory_id: InventoryId, archetype_id: u16) -> Result<u32, DataflowError> {
        let capacity = self.item_storage.get_capacity(inventory_id, archetype_id)?;
        Ok(capacity)
    }

    #[inline]
    pub fn insert_item(&mut self, inventory_id: InventoryId, item: Item) -> Result<(), DataflowError> {
        self.item_storage.insert(inventory_id, item)?;
        Ok(())
    }

    #[inline]
    pub fn remove_item(&mut self, inventory_id: InventoryId, item: Item) -> Result<(), DataflowError> {
        self.item_storage.remove(inventory_id, item)?;
        Ok(())
    }

    #[inline]
    pub fn transfer_item(&mut self, source: InventoryId, destination: InventoryId, item: Item) -> Result<(), DataflowError> {
        self.item_storage.transfer(source, destination, item)?;
        Ok(())
    }

    pub fn apply_item_changes(&mut self, changes: &[ItemChange]) -> Result<(), DataflowError> {
        self.item_storage.apply_changes(changes)?;
        Ok(())
    }

    // resources

    #[inline]
    pub fn insert_resources<T>(&mut self, resource: T) -> Result<(), DataflowError> where T: Resource + 'static,
    {
        self.resource_storage.insert::<T>(resource)?;
        Ok(())
    }

    #[inline]
    pub fn remove_resources<T>(&mut self) -> Result<T, DataflowError> where T: Resource + 'static,
    {
        let resource = self.resource_storage.remove::<T>()?;
        Ok(resource)
    }

    #[inline]
    pub fn find_resources<T>(&self) -> Result<ResourceCell<T>, DataflowError> where T: Resource + 'static,
    {
        let resource = self.resource_storage.find::<T>()?;
        Ok(resource)
    }
}

// error handling

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataflowError {
    RemovalDenied,
    TileError(TileError),
    BlockError(BlockError),
    EntityError(EntityError),
    ItemError(ItemError),
    ResourceError(ResourceError),
}

impl std::fmt::Display for DataflowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RemovalDenied => f.write_str("removal denied"),
            Self::TileError(e) => e.fmt(f),
            Self::BlockError(e) => e.fmt(f),
            Self::EntityError(e) => e.fmt(f),
            Self::ItemError(e) => e.fmt(f),
            Self::ResourceError(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for DataflowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RemovalDenied => None,
            Self::TileError(e) => Some(e),
            Self::BlockError(e) => Some(e),
            Self::EntityError(e) => Some(e),
            Self::ItemError(e) => Some(e),
            Self::ResourceError(e) => Some(e),
        }
    }
}

impl From<TileError> for DataflowError {
    fn from(e: TileError) -> Self {
        Self::TileError(e)
    }
}

impl From<BlockError> for DataflowError {
    fn from(e: BlockError) -> Self {
        Self::BlockError(e)
    }
}

impl From<EntityError> for DataflowError {
    fn from(e: EntityError) -> Self {
        Self::EntityError(e)
    }
}

impl From<ItemError> for DataflowError {
    fn from(e: ItemError) -> Self {
        Self::ItemError(e)
    }
}

impl From<ResourceError> for DataflowError {
    fn from(e: ResourceError) -> Self {
        Self::ResourceError(e)
    }
}

#[cfg(test)]
mod inventory_tests {
    use super::*;

    #[test]
    fn tile_removal_checks_handler() {
        struct Protected;
        impl EventHandler<TileId> for Protected {
            fn can_remove(&self, _: &Dataflow, _: TileId) -> bool { false }
        }

        let mut flow = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![TileInfo {
                display_name: String::new(),
                description: String::new(),
                collision: false,
            }] },
            block_field: BlockFieldInfo { blocks: vec![] },
            entity_field: EntityFieldInfo { entities: vec![] },
            item_storage: ItemStorageInfo { items: vec![] },
            event_handlers: EventHandlers {
                tiles: vec![std::rc::Rc::new(Protected)],
                blocks: vec![],
                entities: vec![],
            },
        });
        let id = flow.insert_tile(Tile::default()).unwrap();
        assert!(matches!(flow.remove_tile(id), Err(DataflowError::RemovalDenied)));
        assert_eq!(flow.find_tile_with_point(IVec2::ZERO), Some(&id));
    }

    #[test]
    fn inventory_lifecycle() {
        let mut flow = Dataflow::new(DataflowInfo {
            tile_field: TileFieldInfo { tiles: vec![] },
            block_field: BlockFieldInfo { blocks: vec![BlockInfo {
                display_name: String::new(),
                description: String::new(),
                size: IVec2::ONE,
                hint_rect: Rect2::new(Vec2::ZERO, Vec2::ONE),
                collision_rect: None,
                y_sorting: false,
            }] },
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
                blocks: vec![std::rc::Rc::new(())],
                entities: vec![std::rc::Rc::new(())],
            },
        });
        let block = flow.insert_block(Block::default()).unwrap();
        let entity = flow.insert_entity(Entity::default()).unwrap();
        let id = flow.insert_inventory(Inventory { owner: InventoryOwner::Block(block, 0), max_stack: 8, max_variety: 1 }).unwrap();
        let other = flow.insert_inventory(Inventory { owner: InventoryOwner::Entity(entity, 0), max_stack: 8, max_variety: 1 }).unwrap();
        let extra = flow.insert_inventory(Inventory { owner: InventoryOwner::Block(block, 9), max_stack: 8, max_variety: 1 }).unwrap();
        let bag = flow.insert_inventory(Inventory { owner: InventoryOwner::Entity(entity, 9), max_stack: 8, max_variety: 1 }).unwrap();
        flow.insert_item(id, Item { archetype_id: 0, amount: 3 }).unwrap();
        let stack = Item { archetype_id: 0, amount: 2 };
        flow.transfer_item(id, other, stack).unwrap();
        assert_eq!(flow.get_item_amount(id, 0).unwrap(), 1);
        assert_eq!(flow.get_item_capacity(other, 0).unwrap(), 6);
        assert_eq!(flow.get_inventory(other).unwrap().max_stack, 8);
        assert!(flow.get_item_archetype(0).is_ok());
        assert!(matches!(flow.transfer_item(id, other, stack), Err(DataflowError::ItemError(ItemError::ItemConflict))));
        struct Deny;
        impl EventHandler<u64> for Deny {
            fn can_remove(&self, _: &Dataflow, _: u64) -> bool { false }
            fn on_remove(&self, _: &mut Dataflow, _: u64) { panic!("unexpected removal") }
        }
        flow.event_handlers.blocks[0] = std::rc::Rc::new(Deny);
        flow.event_handlers.entities[0] = std::rc::Rc::new(Deny);
        let version = flow.get_item_page(id).unwrap().version;
        assert!(matches!(flow.remove_block(block), Err(DataflowError::RemovalDenied)));
        assert!(matches!(flow.remove_entity(entity), Err(DataflowError::RemovalDenied)));
        assert_eq!(flow.get_block_inventory(block, 0), Some(id));
        assert_eq!(flow.get_entity_inventory(entity, 0), Some(other));
        assert_eq!(flow.get_item_page(id).unwrap().version, version);
        assert_eq!(flow.get_block_inventory(block, 9), Some(extra));
        assert_eq!(flow.get_entity_inventory(entity, 9), Some(bag));
        flow.event_handlers.blocks[0] = std::rc::Rc::new(());
        flow.event_handlers.entities[0] = std::rc::Rc::new(());
        flow.remove_block(block).unwrap();
        assert!(flow.get_inventory(id).is_err());
        assert!(flow.insert_inventory(Inventory { owner: InventoryOwner::Block(block, 0), max_stack: 8, max_variety: 1 }).is_err());
        assert_eq!(flow.get_item_amount(other, 0).unwrap(), 2);
        flow.remove_entity(entity).unwrap();
        assert!(flow.get_inventory(extra).is_err());
        assert!(flow.get_inventory(bag).is_err());
        assert!(flow.get_inventory(other).is_err());
        assert!(flow.insert_inventory(Inventory { owner: InventoryOwner::Entity(entity, 0), max_stack: 8, max_variety: 1 }).is_err());
        assert_eq!(flow.insert_entity(Entity::default()).unwrap(), entity);
        assert_eq!(flow.get_entity_inventory(entity, 0), None);
        assert_eq!(flow.get_block_inventory(block, 0), None);
    }
}
