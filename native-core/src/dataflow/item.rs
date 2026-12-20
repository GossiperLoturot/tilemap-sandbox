use super::{BlockId, EntityId};

pub type InventoryId = u64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InventoryOwner {
    /// Global inventory with no associated block or entity.
    #[default]
    Dangling,
    Block(BlockId),
    Entity(EntityId),
}

#[derive(Debug, Clone)]
pub struct ItemInfo {
    pub display_name: String,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct ItemStorageInfo {
    pub items: Vec<ItemInfo>,
}

#[derive(Debug, Clone)]
pub struct ItemArchetype {
    pub display_name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub amount: u32,
    pub archetype_id: u16,
}

#[derive(Debug, Clone, Default)]
pub struct Inventory {
    pub max_variety: u32,
    pub max_stack: u32,
}

#[derive(Debug)]
pub struct ItemPage {
    pub version: u64,
    pub id: InventoryId,
    pub items: Vec<Item>,
}

#[derive(Debug)]
pub struct ItemStorage {
    archetypes: Vec<ItemArchetype>,

    id_index: slab::Slab<u32>,
    pages: Vec<ItemPage>,
    inventories: Vec<Inventory>,
    owners: Vec<InventoryOwner>,
    block_index: ahash::AHashMap<BlockId, InventoryId>,
    entity_index: ahash::AHashMap<EntityId, InventoryId>,
}

impl ItemStorage {
    pub fn new(info: ItemStorageInfo) -> Self {
        let mut archetypes = vec![];

        for item in info.items {
            archetypes.push(ItemArchetype {
                display_name: item.display_name,
                description: item.description,
            });
        }

        Self {
            archetypes,
            id_index: Default::default(),
            pages: Default::default(),
            inventories: Default::default(),
            owners: Default::default(),
            block_index: Default::default(),
            entity_index: Default::default(),
        }
    }

    // inventory

    pub fn insert_inventory(&mut self, inventory: Inventory) -> Result<InventoryId, ItemError> {
        let inventory_id = self.id_index.vacant_key() as u64;

        assert!(self.pages.len() <= u32::MAX as usize, "capacity overflow");
        let page_id = self.pages.len() as u32;
        self.pages.push(ItemPage {
            version: Default::default(),
            id: inventory_id,
            items: Default::default(),
        });
        self.inventories.push(inventory);
        self.owners.push(InventoryOwner::default());
        self.id_index.insert(page_id);

        Ok(inventory_id)
    }

    pub fn remove_inventory(&mut self, inventory_id: InventoryId) -> Result<Inventory, ItemError> {
        let page_id = self.id_index.try_remove(usize::try_from(inventory_id).map_err(|_| ItemError::InventoryNotFound)?).ok_or(ItemError::InventoryNotFound)?;

        let _ = self.pages.swap_remove(page_id as usize);
        let inventory = self.inventories.swap_remove(page_id as usize);
        let owner = self.owners.swap_remove(page_id as usize);
        self.unindex_owner(owner);

        if let Some(page) = self.pages.get(page_id as usize) {
            *self.id_index.get_mut(page.id as usize).unwrap() = page_id;
        }

        Ok(inventory)
    }

    #[inline]
    pub fn get_inventory(&self, inventory_id: InventoryId) -> Result<&Inventory, ItemError> {
        let page_id = self.page_index(inventory_id)?;

        let inventory = self.inventories.get(page_id).unwrap();

        Ok(inventory)
    }

    fn unindex_owner(&mut self, owner: InventoryOwner) {
        match owner {
            InventoryOwner::Block(block) => self.block_index.remove(&block),
            InventoryOwner::Entity(entity) => self.entity_index.remove(&entity),
            InventoryOwner::Dangling => None,
        };
    }

    /// Conflicts leave the existing binding intact.
    fn set_inventory_owner(&mut self, id: InventoryId, owner: InventoryOwner) -> Result<(), ItemError> {
        let page = self.page_index(id)?;
        let previous = self.owners[page];
        if previous == owner {
            return Ok(());
        }

        let entry = match owner {
            InventoryOwner::Block(block) => Some(self.block_index.entry(block)),
            InventoryOwner::Entity(entity) => Some(self.entity_index.entry(entity)),
            InventoryOwner::Dangling => None,
        };
        if let Some(entry) = entry {
            let std::collections::hash_map::Entry::Vacant(slot) = entry else {
                return Err(ItemError::InventoryConflict);
            };
            slot.insert(id);
        }
        self.unindex_owner(previous);
        self.owners[page] = owner;
        Ok(())
    }

    #[inline]
    pub fn set_block_inventory(&mut self, block_id: BlockId, inventory_id: InventoryId) -> Result<(), ItemError> {
        self.set_inventory_owner(inventory_id, InventoryOwner::Block(block_id))
    }

    #[inline]
    pub fn unset_block_inventory(&mut self, block_id: BlockId) -> Result<(), ItemError> {
        if let Some(inventory_id) = self.get_block_inventory(block_id) {
            self.set_inventory_owner(inventory_id, InventoryOwner::Dangling)?;
        }
        Ok(())
    }

    #[inline]
    pub fn set_entity_inventory(&mut self, entity_id: EntityId, inventory_id: InventoryId) -> Result<(), ItemError> {
        self.set_inventory_owner(inventory_id, InventoryOwner::Entity(entity_id))
    }

    #[inline]
    pub fn unset_entity_inventory(&mut self, entity_id: EntityId) -> Result<(), ItemError> {
        if let Some(inventory_id) = self.get_entity_inventory(entity_id) {
            self.set_inventory_owner(inventory_id, InventoryOwner::Dangling)?;
        }
        Ok(())
    }

    pub fn get_block_inventory(&self, block: BlockId) -> Option<InventoryId> {
        self.block_index.get(&block).copied()
    }

    pub fn get_entity_inventory(&self, entity: EntityId) -> Option<InventoryId> {
        self.entity_index.get(&entity).copied()
    }

    // item

    fn page_index(&self, id: InventoryId) -> Result<usize, ItemError> {
        let key = usize::try_from(id).map_err(|_| ItemError::InventoryNotFound)?;
        self.id_index.get(key).map(|&index| index as usize).ok_or(ItemError::InventoryNotFound)
    }

    // Compare against remaining space before adding, even when max_stack is u32::MAX.
    fn destination_space(&self, page: usize, archetype_id: u16) -> (Option<usize>, u32) {
        let inventory = &self.inventories[page];
        let items = &self.pages[page].items;
        if let Some(index) = items.iter().position(|stack| stack.archetype_id == archetype_id) {
            (Some(index), inventory.max_stack - items[index].amount)
        } else if items.len() < inventory.max_variety as usize {
            (None, inventory.max_stack)
        } else {
            (None, 0)
        }
    }

    pub fn get_amount(&self, id: InventoryId, archetype_id: u16) -> Result<u32, ItemError> {
        self.get_archetype(archetype_id)?;
        let page = &self.pages[self.page_index(id)?];
        Ok(page.items.iter().find(|item| item.archetype_id == archetype_id).map_or(0, |item| item.amount))
    }

    /// Additional units that fit, including the limit on distinct item kinds.
    pub fn get_capacity(&self, id: InventoryId, archetype_id: u16) -> Result<u32, ItemError> {
        self.get_archetype(archetype_id)?;
        Ok(self.destination_space(self.page_index(id)?, archetype_id).1)
    }

    pub fn insert(&mut self, inventory_id: InventoryId, item: Item) -> Result<(), ItemError> {
        self.get_archetype(item.archetype_id)?;
        let page = self.page_index(inventory_id)?;
        let (slot, capacity) = self.destination_space(page, item.archetype_id);
        if item.amount == 0 || item.amount > capacity {
            return Err(ItemError::ItemConflict);
        }
        let page = &mut self.pages[page];
        if let Some(index) = slot {
            page.items[index].amount += item.amount;
        } else {
            page.items.push(item);
        }
        page.version = page.version.wrapping_add(1);
        Ok(())
    }

    pub fn remove(&mut self, inventory_id: InventoryId, item: Item) -> Result<(), ItemError> {
        self.get_archetype(item.archetype_id)?;
        let page = self.page_index(inventory_id)?;
        let page = &mut self.pages[page];
        let amount = item.amount;
        let index = page.items.iter()
            .position(|stack| stack.archetype_id == item.archetype_id && stack.amount >= amount && amount > 0)
            .ok_or(ItemError::ItemConflict)?;
        page.items[index].amount -= amount;
        if page.items[index].amount == 0 {
            page.items.swap_remove(index);
        }
        page.version = page.version.wrapping_add(1);
        Ok(())
    }

    /// Move the full amount or leave both inventories and their versions unchanged.
    pub fn transfer(&mut self, source: InventoryId, destination: InventoryId, item: Item) -> Result<(), ItemError> {
        self.get_archetype(item.archetype_id)?;
        let source_page_id = self.page_index(source)?;
        let destination_page_id = self.page_index(destination)?;
        if source_page_id == destination_page_id {
            return Err(ItemError::ItemConflict);
        }
        let amount = item.amount;
        let index = self.pages[source_page_id].items.iter()
            .position(|stack| stack.archetype_id == item.archetype_id && stack.amount >= amount && amount > 0)
            .ok_or(ItemError::ItemConflict)?;
        let (slot, capacity) = self.destination_space(destination_page_id, item.archetype_id);
        if item.amount == 0 || item.amount > capacity {
            return Err(ItemError::ItemConflict);
        }

        let page = &mut self.pages[destination_page_id];
        if let Some(index) = slot {
            page.items[index].amount += item.amount;
        } else {
            page.items.push(item);
        }
        page.version = page.version.wrapping_add(1);

        let page = &mut self.pages[source_page_id];
        page.items[index].amount -= amount;
        if page.items[index].amount == 0 {
            page.items.swap_remove(index);
        }
        page.version = page.version.wrapping_add(1);
        Ok(())
    }

    // archetype

    #[inline]
    pub fn get_archetype(&self, archetype_id: u16) -> Result<&ItemArchetype, ItemError> {
        self.archetypes.get(archetype_id as usize).ok_or(ItemError::ItemInvalidId)
    }

    // transfer page data

    #[inline]
    pub fn get_page(&self, inventory_id: InventoryId) -> Result<&ItemPage, ItemError> {
        let page_id = self.page_index(inventory_id)?;
        let page = self.pages.get(page_id).unwrap();
        Ok(page)
    }
}

// error handling

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemError {
    ItemNotFound,
    ItemConflict,
    ItemInvalidId,

    InventoryNotFound,
    InventoryConflict,
    InventoryInvalidId,
}

impl std::fmt::Display for ItemError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ItemNotFound => write!(f, "not found item error"),
            Self::ItemConflict => write!(f, "conflict item error"),
            Self::ItemInvalidId => write!(f, "invalid id item error"),

            Self::InventoryNotFound => write!(f, "not found inventory error"),
            Self::InventoryConflict => write!(f, "conflict inventory error"),
            Self::InventoryInvalidId => write!(f, "invalid id inventory error"),
        }
    }
}

impl std::error::Error for ItemError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(archetype_id: u16, amount: u32) -> Item {
        Item { archetype_id, amount }
    }

    fn setup() -> (ItemStorage, InventoryId, InventoryId) {
        let info = ItemInfo { display_name: String::new(), description: String::new() };
        let mut storage = ItemStorage::new(ItemStorageInfo { items: vec![info; 3] });
        let a = storage.insert_inventory(Inventory { max_variety: 2, max_stack: u32::MAX }).unwrap();
        let b = storage.insert_inventory(Inventory { max_variety: 1, max_stack: 5 }).unwrap();
        (storage, a, b)
    }

    #[test]
    fn quantities_and_transfer() {
        let (mut s, a, b) = setup();
        assert_eq!(s.get_amount(b, 0), Ok(0));
        assert_eq!(s.get_capacity(b, 0), Ok(5));
        s.insert(a, item(0, 4)).unwrap();
        s.insert(a, item(0, 3)).unwrap();
        s.remove(a, item(0, 2)).unwrap();
        assert_eq!(s.get_amount(a, 0), Ok(5));
        s.transfer(a, b, item(0, 2)).unwrap();
        assert_eq!(s.get_capacity(b, 0), Ok(3));
        assert_eq!(s.get_capacity(b, 1), Ok(0));
        s.transfer(a, b, item(0, 3)).unwrap();
        assert_eq!(s.get_page(a).unwrap().version, 5);
        assert_eq!(s.get_page(b).unwrap().version, 2);
        assert!(s.get_page(a).unwrap().items.is_empty());
        assert_eq!(s.get_capacity(b, 0), Ok(0));
        s.transfer(b, a, item(0, 1)).unwrap();
        assert_eq!(s.get_amount(a, 0), Ok(1));
        assert_eq!(s.get_amount(b, 0), Ok(4));
        s.remove(b, item(0, 4)).unwrap();
        assert_eq!(s.get_capacity(b, 1), Ok(5));
        s.remove_inventory(b).unwrap();
        let reused = s.insert_inventory(Inventory { max_variety: 1, max_stack: 1 }).unwrap();
        assert_eq!(reused, b);
        s.transfer(a, reused, item(0, 1)).unwrap();
        assert_eq!(s.get_amount(reused, 0), Ok(1));
    }

    #[test]
    fn rejected_operations_preserve_pages() {
        use ItemError::{InventoryNotFound, ItemConflict, ItemInvalidId};
        let (mut s, a, b) = setup();
        s.insert(a, item(0, u32::MAX)).unwrap();
        s.insert(a, item(1, 1)).unwrap();
        s.insert(b, item(0, 4)).unwrap();
        let snapshot = |storage: &ItemStorage| {
            storage.pages.iter().map(|page| {
                let contents = page.items.iter().map(|i| (i.archetype_id, i.amount)).collect::<Vec<_>>();
                (page.id, page.version, contents)
            }).collect::<Vec<_>>()
        };
        let before = snapshot(&s);
        for (source, destination, stack, error) in [
            (a, a, item(0, 1), ItemConflict),
            (a, b, item(0, 0), ItemConflict),
            (a, b, item(0, 2), ItemConflict),
            (a, b, item(1, 1), ItemConflict),
            (b, a, item(0, 1), ItemConflict),
            (b, a, item(1, 1), ItemConflict),
            (b, a, item(0, 5), ItemConflict),
            (a, b, item(3, 1), ItemInvalidId),
            (a, 99, item(0, 1), InventoryNotFound),
            (99, a, item(0, 1), InventoryNotFound),
        ] {
            assert_eq!(s.transfer(source, destination, stack), Err(error));
            assert_eq!(snapshot(&s), before);
        }
        assert_eq!(s.insert(a, item(0, 1)), Err(ItemConflict));
        assert_eq!(s.insert(b, item(0, 0)), Err(ItemConflict));
        assert_eq!(s.remove(a, item(0, 0)), Err(ItemConflict));
        assert_eq!(s.remove(b, item(0, 5)), Err(ItemConflict));
        assert_eq!(s.get_amount(a, 3), Err(ItemInvalidId));
        assert_eq!(s.get_capacity(99, 0), Err(InventoryNotFound));
        assert_eq!(snapshot(&s), before);
    }

    #[test]
    fn inventory_ownership() {
        let mut storage = ItemStorage::new(ItemStorageInfo { items: vec![] });
        let a = storage.insert_inventory(Inventory::default()).unwrap();
        let b = storage.insert_inventory(Inventory::default()).unwrap();
        storage.set_block_inventory(1, a).unwrap();
        storage.set_entity_inventory(1, b).unwrap();
        storage.set_entity_inventory(1, b).unwrap();
        assert_eq!(storage.set_entity_inventory(1, a), Err(ItemError::InventoryConflict));
        assert_eq!(storage.get_block_inventory(1), Some(a));
        assert_eq!(storage.get_entity_inventory(1), Some(b));
        storage.unset_block_inventory(1).unwrap();
        storage.unset_block_inventory(1).unwrap();
        assert_eq!(storage.get_block_inventory(1), None);
        storage.set_block_inventory(1, b).unwrap();
        assert_eq!(storage.get_entity_inventory(1), None);
        storage.remove_inventory(a).unwrap();
        assert_eq!(storage.get_block_inventory(1), Some(b));
        storage.remove_inventory(b).unwrap();
        assert_eq!(storage.get_block_inventory(1), None);
        assert_eq!(storage.set_entity_inventory(1, b), Err(ItemError::InventoryNotFound));
        let reused = storage.insert_inventory(Inventory::default()).unwrap();
        assert_eq!(reused, b);
    }
}
