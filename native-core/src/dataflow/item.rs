use super::{BlockId, EntityId};

pub type InventoryId = u64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InventoryOwner {
    /// Global inventory with no associated block or entity.
    #[default]
    Global,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    pub amount: u32,
    pub archetype_id: u16,
}

#[derive(Debug, Clone, Default)]
pub struct Inventory {
    pub owner: InventoryOwner,
    pub max_variety: u32,
    pub max_stack: u32,
}

#[derive(Debug, Clone)]
pub enum ItemChange {
    Insert { inventory_id: InventoryId, item: Item },
    Remove { inventory_id: InventoryId, item: Item },
    Transfer { source: InventoryId, destination: InventoryId, item: Item },
}

#[derive(Debug, Clone)]
pub struct ItemPage {
    pub version: u64,
    pub id: InventoryId,
    pub items: Vec<Item>,
    reserved: Vec<Item>,
}

impl ItemPage {
    fn reserved(&self, kind: u16) -> u32 {
        self.reserved.iter().find(|v| v.archetype_id == kind).map_or(0, |v| v.amount)
    }
}

#[derive(Debug)]
pub struct ItemStorage {
    archetypes: Vec<ItemArchetype>,

    id_index: slab::Slab<u32>,
    pages: Vec<ItemPage>,
    inventories: Vec<Inventory>,
    owner_index: ahash::AHashMap<InventoryOwner, InventoryId>,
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
            owner_index: Default::default(),
        }
    }

    // inventory

    pub fn insert_inventory(&mut self, inventory: Inventory) -> Result<InventoryId, ItemError> {
        let inventory_id = self.id_index.vacant_key() as u64;

        assert!(self.pages.len() <= u32::MAX as usize, "capacity overflow");
        let page_id = self.pages.len() as u32;
        if inventory.owner != InventoryOwner::Global {
            match self.owner_index.entry(inventory.owner) {
                std::collections::hash_map::Entry::Occupied(_) => return Err(ItemError::InventoryConflict),
                std::collections::hash_map::Entry::Vacant(entry) => { entry.insert(inventory_id); }
            }
        }
        self.pages.push(ItemPage {
            version: Default::default(),
            id: inventory_id,
            items: Default::default(),
            reserved: Vec::new(),
        });
        self.inventories.push(inventory);
        self.id_index.insert(page_id);

        Ok(inventory_id)
    }

    pub fn set_reservation(&mut self, id: InventoryId, items: &[Item]) -> Result<(), ItemError> {
        let index = self.page_index(id)?;
        for (i, item) in items.iter().enumerate() {
            if item.amount == 0 || items[..i].iter().any(|v| v.archetype_id == item.archetype_id)
                || self.get_amount(id, item.archetype_id)? < item.amount {
                return Err(ItemError::ItemConflict);
            }
        }
        self.pages[index].reserved.clear();
        self.pages[index].reserved.extend_from_slice(items);
        Ok(())
    }

    pub fn remove_inventory(&mut self, inventory_id: InventoryId) -> Result<Inventory, ItemError> {
        if !self.pages[self.page_index(inventory_id)?].reserved.is_empty() {
            return Err(ItemError::InventoryConflict);
        }
        let page_id = self.id_index.try_remove(usize::try_from(inventory_id).map_err(|_| ItemError::InventoryNotFound)?).ok_or(ItemError::InventoryNotFound)?;

        let _ = self.pages.swap_remove(page_id as usize);
        let inventory = self.inventories.swap_remove(page_id as usize);
        if inventory.owner != InventoryOwner::Global {
            self.owner_index.remove(&inventory.owner);
        }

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

    pub fn get_block_inventory(&self, block: BlockId) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Block(block)).copied()
    }

    pub fn get_entity_inventory(&self, entity: EntityId) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Entity(entity)).copied()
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
            .position(|stack| stack.archetype_id == item.archetype_id && amount > 0
                && stack.amount - page.reserved(item.archetype_id) >= amount)
            .ok_or(ItemError::ItemConflict)?;
        page.items[index].amount -= amount;
        if page.items[index].amount == 0 {
            page.items.swap_remove(index);
        }
        page.version = page.version.wrapping_add(1);
        Ok(())
    }

    /// Apply in order. No live page changes until every operation succeeds.
    pub fn apply_changes(&mut self, changes: &[ItemChange]) -> Result<(), ItemError> {
        let mut staged = ahash::AHashMap::new();
        for change in changes {
            let (from, to, item) = match change {
                ItemChange::Insert { inventory_id, item } => (None, Some(*inventory_id), item),
                ItemChange::Remove { inventory_id, item } => (Some(*inventory_id), None, item),
                ItemChange::Transfer { source, destination, item } => (Some(*source), Some(*destination), item),
            };
            self.get_archetype(item.archetype_id)?;
            if from == to || item.amount == 0 {
                return Err(ItemError::ItemConflict);
            }
            if let Some(id) = from {
                let i = self.page_index(id)?;
                let page = staged.entry(i).or_insert_with(|| self.pages[i].clone());
                let slot = page.items.iter().position(|v| v.archetype_id == item.archetype_id)
                    .ok_or(ItemError::ItemConflict)?;
                let reserved = page.reserved(item.archetype_id);
                let stack = &mut page.items[slot];
                stack.amount = stack.amount.checked_sub(item.amount)
                    .filter(|&left| left >= reserved).ok_or(ItemError::ItemConflict)?;
                if stack.amount == 0 {
                    page.items.swap_remove(slot);
                }
            }
            if let Some(id) = to {
                let i = self.page_index(id)?;
                let page = staged.entry(i).or_insert_with(|| self.pages[i].clone());
                let inventory = &self.inventories[i];
                if let Some(stack) = page.items.iter_mut().find(|v| v.archetype_id == item.archetype_id) {
                    stack.amount = stack.amount.checked_add(item.amount)
                        .filter(|&amount| amount <= inventory.max_stack).ok_or(ItemError::ItemConflict)?;
                } else if page.items.len() < inventory.max_variety as usize && item.amount <= inventory.max_stack {
                    page.items.push(item.clone());
                } else {
                    return Err(ItemError::ItemConflict);
                }
            }
        }
        for (i, mut page) in staged {
            if self.pages[i].items != page.items {
                page.version = page.version.wrapping_add(1);
                self.pages[i] = page;
            }
        }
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
            .position(|stack| stack.archetype_id == item.archetype_id && amount > 0
                && stack.amount - self.pages[source_page_id].reserved(item.archetype_id) >= amount)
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
        let a = storage.insert_inventory(Inventory { owner: InventoryOwner::Global, max_variety: 2, max_stack: u32::MAX }).unwrap();
        let b = storage.insert_inventory(Inventory { owner: InventoryOwner::Global, max_variety: 1, max_stack: 5 }).unwrap();
        (storage, a, b)
    }

    #[test]
    fn atomic_recipe_and_transfers() {
        use ItemChange::*;
        let (mut s, a, b) = setup();
        s.apply_changes(&[
            Insert { inventory_id: a, item: item(0, 2) },
            Insert { inventory_id: a, item: item(1, 1) },
        ]).unwrap();
        s.apply_changes(&[
            Remove { inventory_id: a, item: item(0, 2) },
            Remove { inventory_id: a, item: item(1, 1) },
            Insert { inventory_id: a, item: item(2, 5) },
            Transfer { source: a, destination: b, item: item(2, 2) },
            Transfer { source: a, destination: b, item: item(2, 3) },
        ]).unwrap();
        assert!(s.get_page(a).unwrap().items.is_empty());
        assert_eq!(s.get_page(b).unwrap().items, [item(2, 5)]);
        assert_eq!(s.get_page(a).unwrap().version, 2);
        assert_eq!(s.get_page(b).unwrap().version, 1);
    }

    #[test]
    fn batch_failure_preserves_every_page() {
        use ItemChange::*;
        let (mut s, a, b) = setup();
        s.insert(a, item(0, u32::MAX)).unwrap();
        s.apply_changes(&[]).unwrap();
        for bad in [
            Insert { inventory_id: a, item: item(0, 2) },
            Insert { inventory_id: b, item: item(0, 5) },
            Insert { inventory_id: b, item: item(1, 1) },
            Insert { inventory_id: a, item: item(3, 1) },
            Remove { inventory_id: b, item: item(0, 2) },
            Remove { inventory_id: b, item: item(0, 0) },
            Transfer { source: a, destination: a, item: item(0, 1) },
            Transfer { source: a, destination: u64::MAX, item: item(0, 1) },
        ] {
            assert!(s.apply_changes(&[
                Transfer { source: a, destination: b, item: item(0, 1) }, bad,
            ]).is_err());
            assert_eq!(s.get_page(a).unwrap().items, [item(0, u32::MAX)]);
            assert!(s.get_page(b).unwrap().items.is_empty());
            assert_eq!(s.get_page(a).unwrap().version, 1);
            assert_eq!(s.get_page(b).unwrap().version, 0);
        }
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
        let reused = s.insert_inventory(Inventory { owner: InventoryOwner::Global, max_variety: 1, max_stack: 1 }).unwrap();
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
        let block = Inventory { owner: InventoryOwner::Block(1), ..Default::default() };
        let entity = Inventory { owner: InventoryOwner::Entity(1), ..Default::default() };
        let a = storage.insert_inventory(block.clone()).unwrap();
        let b = storage.insert_inventory(entity.clone()).unwrap();
        assert_eq!(storage.insert_inventory(block), Err(ItemError::InventoryConflict));
        assert_eq!(storage.insert_inventory(entity), Err(ItemError::InventoryConflict));
        assert_eq!(storage.pages.len(), 2);
        assert_eq!(storage.get_block_inventory(1), Some(a));
        assert_eq!(storage.get_entity_inventory(1), Some(b));
        storage.remove_inventory(a).unwrap();
        assert_eq!(storage.get_block_inventory(1), None);
        assert_eq!(storage.get_inventory(b).unwrap().owner, InventoryOwner::Entity(1));
        storage.remove_inventory(b).unwrap();
        assert_eq!(storage.get_entity_inventory(1), None);
        let reused = storage.insert_inventory(Inventory::default()).unwrap();
        assert_eq!(reused, b);
        assert!(storage.owner_index.is_empty());
    }
}
