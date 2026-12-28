use super::{BlockId, EntityId, TileId};

pub type InventoryId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InventoryOwner {
    Global,
    Tile(TileId),
    Block(BlockId),
    Entity(EntityId),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ItemKind {
    #[default]
    Solid,
    Liquid,
    Energy,
}

#[derive(Debug, Clone)]
pub struct ItemInfo {
    pub kind: ItemKind,
    pub display_name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy)]
pub struct InventoryInfo {
    pub kind: ItemKind,
    pub max_variety: u32,
    pub max_stack: u32,
}

#[derive(Debug, Clone)]
pub struct ItemStorageInfo {
    pub items: Vec<ItemInfo>,
    pub inventories: Vec<InventoryInfo>,
}

#[derive(Debug, Clone)]
pub struct ItemArchetype {
    pub kind: ItemKind,
    pub display_name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemStack {
    pub amount: u32,
    pub archetype_id: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryArchetype {
    pub kind: ItemKind,
    pub max_variety: u32,
    pub max_stack: u32,
}

#[derive(Debug, Clone)]
pub struct Inventory {
    pub owner: InventoryOwner,
    pub archetype_id: u16,
    pub version: u64,
    pub stacks: Vec<ItemStack>,
}

impl Inventory {
    fn space(&self, inventory_archetype: &InventoryArchetype, item_archetype: &ItemArchetype, item_archetype_id: u16) -> (Option<usize>, u32) {
        if inventory_archetype.kind != item_archetype.kind {
            return (None, 0);
        }

        if let Some(index) = self.stacks.iter().position(|stack| stack.archetype_id == item_archetype_id) {
            (Some(index), inventory_archetype.max_stack - self.stacks[index].amount)
        } else if self.stacks.len() < inventory_archetype.max_variety as usize {
            (None, inventory_archetype.max_stack)
        } else {
            (None, 0)
        }
    }

    fn insert(&mut self, inventory_archetype: &InventoryArchetype, item_archetype: &ItemArchetype, item: &ItemStack) -> Result<(), ItemError> {
        let (slot, capacity) = self.space(inventory_archetype, item_archetype, item.archetype_id);

        if item.amount == 0 || item.amount > capacity {
            return Err(ItemError::ItemConflict);
        }

        if let Some(index) = slot {
            self.stacks[index].amount += item.amount;
        } else {
            self.stacks.push(*item);
        }
        Ok(())
    }

    fn remove(&mut self, item: &ItemStack) -> Result<(), ItemError> {
        let index = self.stacks.iter().position(|stack| stack.archetype_id == item.archetype_id)
            .ok_or(ItemError::ItemConflict)?;

        let stack = &mut self.stacks[index];
        if item.amount == 0 || item.amount > stack.amount {
            return Err(ItemError::ItemConflict);
        }

        stack.amount -= item.amount;
        if stack.amount == 0 {
            self.stacks.swap_remove(index);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct ItemStorage {
    item_archetypes: Vec<ItemArchetype>,
    inventory_archetypes: Vec<InventoryArchetype>,

    id_index: slab::Slab<u32>,
    inventories: Vec<Inventory>,
    inventory_ids: Vec<InventoryId>,

    owner_index: ahash::AHashMap<InventoryOwner, Vec<InventoryId>>,
}

impl ItemStorage {
    pub fn new(info: ItemStorageInfo) -> Self {
        let mut item_archetypes = vec![];
        for item in info.items {
            item_archetypes.push(ItemArchetype {
                kind: item.kind,
                display_name: item.display_name,
                description: item.description,
            });
        }

        let mut inventory_archetypes = vec![];
        for inventory in info.inventories {
            inventory_archetypes.push(InventoryArchetype {
                kind: inventory.kind,
                max_variety: inventory.max_variety,
                max_stack: inventory.max_stack,
            });
        }

        Self {
            item_archetypes,
            inventory_archetypes,
            id_index: Default::default(),
            inventories: Default::default(),
            inventory_ids: Default::default(),
            owner_index: Default::default(),
        }
    }

    // inventory

    /// Register all slots for an owner at once, in the supplied order.
    pub fn insert_inventories(&mut self, owner: InventoryOwner, inventory_archetype_ids: &[u16]) -> Result<&[InventoryId], ItemError> {
        if self.owner_index.contains_key(&owner) {
            return Err(ItemError::InventoryConflict);
        }

        if inventory_archetype_ids.is_empty() {
            return Ok(&[]);
        }

        assert!(inventory_archetype_ids.len() <= u16::MAX as usize + 1, "capacity overflow");
        for archetype_id in inventory_archetype_ids {
            self.inventory_archetypes.get(*archetype_id as usize).ok_or(ItemError::InventoryInvalidId)?;
        }

        let slots = self.owner_index.entry(owner).or_default();
        for archetype_id in inventory_archetype_ids {
            assert!(self.inventories.len() <= u32::MAX as usize, "capacity overflow");
            let address = self.inventories.len() as u32;
            let id = self.id_index.insert(address) as InventoryId;

            self.inventories.push(Inventory {
                owner,
                archetype_id: *archetype_id,
                version: Default::default(),
                stacks: Default::default(),
            });
            self.inventory_ids.push(id);
            slots.push(id);
        }
        Ok(slots)
    }

    pub fn remove_inventories(&mut self, owner: InventoryOwner) -> Result<(), ItemError> {
        if let Some(slots) = self.owner_index.remove(&owner) {
            for id in slots {
                let address = self.id_index.try_remove(id as usize).ok_or(ItemError::InventoryNotFound)?;
                let _ = self.inventories.swap_remove(address as usize);
                let _ = self.inventory_ids.swap_remove(address as usize);

                if let Some(&id) = self.inventory_ids.get(address as usize) {
                    *self.id_index.get_mut(id as usize).unwrap() = address;
                }
            }
        }
        Ok(())
    }

    #[inline]
    pub fn get_inventory(&self, id: InventoryId) -> Result<&Inventory, ItemError> {
        let address = *self.id_index.get(id as usize).ok_or(ItemError::InventoryNotFound)?;
        let inventory = self.inventories.get(address as usize).unwrap();
        Ok(inventory)
    }

    #[inline]
    pub fn get_global_inventory(&self, slot: u16) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Global)?.get(slot as usize).copied()
    }

    #[inline]
    pub fn get_tile_inventory(&self, tile: TileId, slot: u16) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Tile(tile))?.get(slot as usize).copied()
    }

    #[inline]
    pub fn get_block_inventory(&self, block: BlockId, slot: u16) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Block(block))?.get(slot as usize).copied()
    }

    #[inline]
    pub fn get_entity_inventory(&self, entity: EntityId, slot: u16) -> Option<InventoryId> {
        self.owner_index.get(&InventoryOwner::Entity(entity))?.get(slot as usize).copied()
    }

    // item

    pub fn get_amount(&self, inventory_id: InventoryId, item_archetype_id: u16) -> Result<u32, ItemError> {
        let _ = self.item_archetypes.get(item_archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;

        let address = *self.id_index.get(inventory_id as usize).ok_or(ItemError::InventoryNotFound)?;
        let inventory = self.inventories.get(address as usize).unwrap();

        let amount = inventory.stacks.iter()
            .find(|stack| stack.archetype_id == item_archetype_id)
            .map_or(0, |stack| stack.amount);
        Ok(amount)
    }

    pub fn get_capacity(&self, inventory_id: InventoryId, item_archetype_id: u16) -> Result<u32, ItemError> {
        let item_archetype = self.item_archetypes.get(item_archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;

        let address = *self.id_index.get(inventory_id as usize).ok_or(ItemError::InventoryNotFound)?;
        let inventory = self.inventories.get(address as usize).unwrap();
        let inventory_archetype = self.inventory_archetypes.get(inventory.archetype_id as usize).unwrap();

        let (_, capacity) = inventory.space(inventory_archetype, item_archetype, item_archetype_id);
        Ok(capacity)
    }

    pub fn insert(&mut self, inventory_id: InventoryId, item: ItemStack) -> Result<(), ItemError> {
        let item_archetype = self.item_archetypes.get(item.archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;

        let address = *self.id_index.get(inventory_id as usize).ok_or(ItemError::InventoryNotFound)?;
        let inventory = self.inventories.get_mut(address as usize).unwrap();
        let inventory_archetype = self.inventory_archetypes.get(inventory.archetype_id as usize).unwrap();

        inventory.insert(inventory_archetype, item_archetype, &item)?;
        inventory.version += 1;
        Ok(())
    }

    pub fn remove(&mut self, inventory_id: InventoryId, item: ItemStack) -> Result<(), ItemError> {
        let _ = self.item_archetypes.get(item.archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;

        let address = *self.id_index.get(inventory_id as usize).ok_or(ItemError::InventoryNotFound)?;
        let inventory = self.inventories.get_mut(address as usize).unwrap();

        inventory.remove(&item)?;
        inventory.version += 1;
        Ok(())
    }

    fn exchanged(&self, id: InventoryId, consumed: &[ItemStack], produced: &[ItemStack]) -> Result<Inventory, ItemError> {
        let mut next = self.get_inventory(id)?.clone();
        let limits = self.get_inventory_archetype(next.archetype_id)?;
        for stack in consumed {
            next.remove(stack)?;
        }
        for stack in produced {
            let item = self.item_archetypes.get(stack.archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;
            next.insert(limits, item, stack)?;
        }
        Ok(next)
    }

    pub fn can_exchange(&self, id: InventoryId, consumed: &[ItemStack], produced: &[ItemStack]) -> bool {
        self.exchanged(id, consumed, produced).is_ok()
    }

    /// Commit the complete exchange with a single version change.
    pub fn exchange(&mut self, id: InventoryId, consumed: &[ItemStack], produced: &[ItemStack]) -> Result<(), ItemError> {
        let mut next = self.exchanged(id, consumed, produced)?;
        next.version = next.version.wrapping_add(1);
        let address = self.id_index[id as usize] as usize;
        self.inventories[address] = next;
        Ok(())
    }

    /// Move the full amount or leave both inventories and their versions unchanged.
    pub fn transfer(&mut self, source: InventoryId, destination: InventoryId, item: ItemStack) -> Result<(), ItemError> {
        let item_archetype = self.item_archetypes.get(item.archetype_id as usize).ok_or(ItemError::ItemInvalidId)?;

        let source_address = *self.id_index.get(source as usize).ok_or(ItemError::InventoryNotFound)?;
        let destination_address = *self.id_index.get(destination as usize).ok_or(ItemError::InventoryNotFound)?;
        let [source, destination] = self.inventories.get_disjoint_mut([source_address as usize, destination_address as usize])
            .map_err(|_| ItemError::ItemConflict)?;

        // Check the destination before removing anything from the source.
        let inventory_archetype = self.inventory_archetypes.get(destination.archetype_id as usize).unwrap();
        let (slot, capacity) = destination.space(inventory_archetype, item_archetype, item.archetype_id);
        if item.amount > capacity {
            return Err(ItemError::ItemConflict);
        }

        source.remove(&item)?;
        source.version += 1;
        if let Some(index) = slot {
            destination.stacks[index].amount += item.amount;
        } else {
            destination.stacks.push(item);
        }
        destination.version += 1;
        Ok(())
    }

    // item archetype

    #[inline]
    pub fn get_item_archetype(&self, item_archetype_id: u16) -> Result<&ItemArchetype, ItemError> {
        self.item_archetypes.get(item_archetype_id as usize).ok_or(ItemError::ItemInvalidId)
    }

    #[inline]
    pub fn get_inventory_archetype(&self, inventory_archetype_id: u16) -> Result<&InventoryArchetype, ItemError> {
        self.inventory_archetypes.get(inventory_archetype_id as usize).ok_or(ItemError::InventoryInvalidId)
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

    fn item(item_archetype_id: u16, amount: u32) -> ItemStack {
        ItemStack { archetype_id: item_archetype_id, amount }
    }

    fn setup() -> (ItemStorage, InventoryId, InventoryId) {
        let info = ItemInfo { kind: ItemKind::Solid, display_name: String::new(), description: String::new() };
        let mut storage = ItemStorage::new(ItemStorageInfo {
            items: vec![info; 3],
            inventories: vec![
                InventoryInfo { kind: ItemKind::Solid, max_variety: 2, max_stack: u32::MAX },
                InventoryInfo { kind: ItemKind::Solid, max_variety: 1, max_stack: 5 },
                InventoryInfo { kind: ItemKind::Solid, max_variety: 2, max_stack: 5 },
                InventoryInfo { kind: ItemKind::Solid, max_variety: 1, max_stack: 1 },
            ],
        });
        let a = storage.insert_inventories(InventoryOwner::Entity(1), &[0]).unwrap()[0];
        let b = storage.insert_inventories(InventoryOwner::Block(1), &[1]).unwrap()[0];
        (storage, a, b)
    }

    #[test]
    fn exchange_is_atomic_and_reuses_freed_space() {
        let (mut storage, _, id) = setup();
        storage.insert(id, item(0, 5)).unwrap();
        let consumed = [item(0, 5)];
        assert!(!storage.can_exchange(id, &consumed, &[item(1, 6)]));
        assert!(storage.exchange(id, &consumed, &[item(1, 1), item(2, 1)]).is_err());
        assert_eq!(storage.get_inventory(id).unwrap().stacks, consumed);
        assert_eq!(storage.get_inventory(id).unwrap().version, 1);
        storage.exchange(id, &consumed, &[item(1, 5)]).unwrap();
        assert_eq!(storage.get_inventory(id).unwrap().stacks, [item(1, 5)]);
        assert_eq!(storage.get_inventory(id).unwrap().version, 2);
    }

    #[test]
    fn all_kinds_use_one_quantity_api() {
        let kinds = [ItemKind::Solid, ItemKind::Liquid, ItemKind::Energy];
        let items = kinds.into_iter().map(|kind| ItemInfo {
            kind, display_name: String::new(), description: String::new(),
        }).collect();
        let inventories = kinds.into_iter().map(|kind| InventoryInfo {
            kind, max_variety: 3, max_stack: 1000,
        }).collect();
        let mut storage = ItemStorage::new(ItemStorageInfo { items, inventories });
        storage.insert_inventories(InventoryOwner::Entity(1), &[0, 1, 2]).unwrap();
        storage.insert_inventories(InventoryOwner::Block(1), &[0, 1, 2]).unwrap();
        for (id, amount) in [(0, 2), (1, 500), (2, 1000)] {
            let source = storage.get_entity_inventory(1, id).unwrap();
            let destination = storage.get_block_inventory(1, id).unwrap();
            assert_eq!(storage.get_item_archetype(id).unwrap().kind, kinds[id as usize]);
            storage.insert(source, item(id, amount)).unwrap();
            assert_eq!(storage.get_capacity(source, id).unwrap(), 1000 - amount);
            storage.transfer(source, destination, item(id, 1)).unwrap();
            assert_eq!(storage.get_amount(source, id).unwrap(), amount - 1);
            assert_eq!(storage.get_amount(destination, id).unwrap(), 1);
        }
    }

    #[test]
    fn variety_limit_only_blocks_new_item_archetypes() {
        let (mut storage, _, inventory_id) = setup();
        storage.insert(inventory_id, item(0, 2)).unwrap();
        assert_eq!(storage.get_capacity(inventory_id, 0).unwrap(), 3);
        assert_eq!(storage.get_capacity(inventory_id, 1).unwrap(), 0);
        assert_eq!(storage.insert(inventory_id, item(1, 1)), Err(ItemError::ItemConflict));

        storage.insert(inventory_id, item(0, 3)).unwrap();
        assert_eq!(storage.get_inventory(inventory_id).unwrap().stacks, [item(0, 5)]);
    }

    #[test]
    fn full_stack_never_spills_into_an_unused_slot() {
        let (mut storage, unlimited, source) = setup();
        let destination = storage.insert_inventories(InventoryOwner::Global, &[2]).unwrap()[0];
        storage.insert(source, item(0, 2)).unwrap();
        storage.insert(destination, item(0, 4)).unwrap();
        assert_eq!(storage.insert(destination, item(0, 2)), Err(ItemError::ItemConflict));
        storage.insert(destination, item(0, 1)).unwrap();
        assert_eq!(storage.get_capacity(destination, 0).unwrap(), 0);
        assert_eq!(storage.get_capacity(destination, 1).unwrap(), 5);
        assert_eq!(storage.insert(destination, item(0, 1)), Err(ItemError::ItemConflict));
        assert_eq!(storage.transfer(source, destination, item(0, 1)), Err(ItemError::ItemConflict));
        assert_eq!(storage.get_inventory(destination).unwrap().stacks, [item(0, 5)]);
        assert_eq!(storage.get_amount(source, 0).unwrap(), 2);
        storage.insert(unlimited, item(0, u32::MAX)).unwrap();
        assert_eq!(storage.insert(unlimited, item(0, 1)), Err(ItemError::ItemConflict));
        assert_eq!(storage.get_inventory(unlimited).unwrap().stacks, [item(0, u32::MAX)]);
    }

    #[test]
    fn liquid_only_inventory_rejects_other_kinds_atomically() {
        let items = [ItemKind::Solid, ItemKind::Liquid, ItemKind::Energy].into_iter()
            .map(|kind| ItemInfo { kind, display_name: String::new(), description: String::new() })
            .collect();
        let mut storage = ItemStorage::new(ItemStorageInfo {
            items,
            inventories: vec![
                InventoryInfo { kind: ItemKind::Solid, max_variety: 3, max_stack: 100 },
                InventoryInfo { kind: ItemKind::Liquid, max_variety: 3, max_stack: 100 },
            ],
        });
        let owner = InventoryOwner::Block(7);
        let ids = storage.insert_inventories(owner, &[0, 1]).unwrap();
        let (source, tank) = (ids[0], ids[1]);
        assert_eq!(storage.get_block_inventory(7, 0), Some(source));
        assert_eq!(storage.get_block_inventory(7, 1), Some(tank));
        storage.insert(source, item(0, 1)).unwrap();
        storage.insert(tank, item(1, 20)).unwrap();
        assert_eq!(storage.get_capacity(tank, 1).unwrap(), 80);
        assert_eq!(storage.get_capacity(tank, 0).unwrap(), 0);
        assert_eq!(storage.insert(tank, item(2, 1)), Err(ItemError::ItemConflict));
        assert_eq!(storage.transfer(source, tank, item(0, 1)), Err(ItemError::ItemConflict));
        assert_eq!(storage.get_amount(tank, 1).unwrap(), 20);
        assert_eq!(storage.get_amount(source, 0).unwrap(), 1);
        assert_eq!(storage.get_inventory(tank).unwrap().version, 1);
        assert_eq!(storage.get_inventory(source).unwrap().version, 1);
    }

    #[test]
    fn global_slots_are_registered_and_removed_together() {
        let (mut storage, entity, block) = setup();
        let owner = InventoryOwner::Global;
        assert!(storage.insert_inventories(owner, &[]).unwrap().is_empty());
        assert_eq!(storage.insert_inventories(owner, &[1, u16::MAX]), Err(ItemError::InventoryInvalidId));
        assert_eq!(storage.get_global_inventory(0), None);
        let ids = storage.insert_inventories(owner, &[0, 1, 2]).unwrap();
        let (first, second, third) = (ids[0], ids[1], ids[2]);
        assert_eq!(storage.insert_inventories(owner, &[1]), Err(ItemError::InventoryConflict));
        assert_eq!(storage.insert_inventories(owner, &[]), Err(ItemError::InventoryConflict));
        assert_eq!(storage.get_global_inventory(0), Some(first));
        assert_eq!(storage.get_global_inventory(1), Some(second));
        assert_eq!(storage.get_global_inventory(2), Some(third));
        assert_eq!(storage.get_inventory(second).unwrap().archetype_id, 1);
        assert_eq!(storage.get_inventory(third).unwrap().archetype_id, 2);
        assert_eq!(storage.get_global_inventory(3), None);

        storage.remove_inventories(owner).unwrap();
        assert_eq!(storage.get_global_inventory(0), None);
        for id in [first, second, third] {
            assert!(storage.get_inventory(id).is_err());
        }
        assert_eq!(storage.get_entity_inventory(1, 0), Some(entity));
        assert_eq!(storage.get_block_inventory(1, 0), Some(block));
    }

    #[test]
    fn global_and_tile_inventories_are_independent() {
        let (mut storage, _, block) = setup();
        let config = InventoryArchetype { max_variety: 1, kind: ItemKind::Solid, max_stack: 5 };
        let tile = storage.insert_inventories(InventoryOwner::Tile(1), &[1]).unwrap()[0];
        let global = storage.insert_inventories(InventoryOwner::Global, &[1]).unwrap()[0];
        assert_eq!(storage.get_tile_inventory(1, 0), Some(tile));
        let inventory_archetype_id = storage.get_inventory(global).unwrap().archetype_id;
        assert_eq!(storage.get_inventory(tile).unwrap().archetype_id, inventory_archetype_id);
        storage.insert(global, item(0, 2)).unwrap();
        assert_eq!(storage.get_inventory_archetype(inventory_archetype_id).unwrap(), &config);
        assert_eq!(storage.get_inventory(global).unwrap().version, 1);
        assert_eq!(storage.get_inventory(tile).unwrap().version, 0);
        assert_eq!(storage.get_capacity(tile, 0).unwrap(), 5);
        storage.remove_inventories(InventoryOwner::Tile(1)).unwrap();
        assert_eq!(storage.get_tile_inventory(1, 0), None);
        assert_eq!(storage.get_block_inventory(1, 0), Some(block));
        assert_eq!(storage.get_global_inventory(0), Some(global));
        assert_eq!(storage.get_capacity(global, 0).unwrap(), 3);
    }

    #[test]
    fn recipe_and_transfers() {
        let (mut s, a, b) = setup();
        s.insert(a, item(0, 2)).unwrap();
        s.insert(a, item(1, 1)).unwrap();
        s.remove(a, item(0, 2)).unwrap();
        s.remove(a, item(1, 1)).unwrap();
        s.insert(a, item(2, 5)).unwrap();
        s.transfer(a, b, item(2, 2)).unwrap();
        s.transfer(a, b, item(2, 3)).unwrap();
        assert!(s.get_inventory(a).unwrap().stacks.is_empty());
        assert_eq!(s.get_inventory(b).unwrap().stacks, [item(2, 5)]);
        assert_eq!(s.get_inventory(a).unwrap().version, 7);
        assert_eq!(s.get_inventory(b).unwrap().version, 2);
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
        assert_eq!(s.get_inventory(a).unwrap().version, 5);
        assert_eq!(s.get_inventory(b).unwrap().version, 2);
        assert!(s.get_inventory(a).unwrap().stacks.is_empty());
        assert_eq!(s.get_capacity(b, 0), Ok(0));
        s.transfer(b, a, item(0, 1)).unwrap();
        assert_eq!(s.get_amount(a, 0), Ok(1));
        assert_eq!(s.get_amount(b, 0), Ok(4));
        s.remove(b, item(0, 4)).unwrap();
        assert_eq!(s.get_capacity(b, 1), Ok(5));
        s.remove_inventories(InventoryOwner::Block(1)).unwrap();
        let reused = s.insert_inventories(InventoryOwner::Block(1), &[3]).unwrap()[0];
        assert_eq!(reused, b);
        s.transfer(a, reused, item(0, 1)).unwrap();
        assert_eq!(s.get_amount(reused, 0), Ok(1));
    }

    #[test]
    fn rejected_operations_preserve_inventories() {
        use ItemError::{InventoryNotFound, ItemConflict, ItemInvalidId};
        let (mut s, a, b) = setup();
        s.insert(a, item(0, u32::MAX)).unwrap();
        s.insert(a, item(1, 1)).unwrap();
        s.insert(b, item(0, 4)).unwrap();
        let snapshot = |storage: &ItemStorage| {
            storage.inventory_ids.iter().zip(&storage.inventories).map(|(&id, inventory)| {
                let contents = inventory.stacks.iter().map(|i| (i.archetype_id, i.amount)).collect::<Vec<_>>();
                (id, inventory.version, contents)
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
            (99, 99, item(0, 1), InventoryNotFound),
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
        let limits = InventoryInfo { max_variety: 1, kind: ItemKind::Solid, max_stack: 8 };
        let mut storage = ItemStorage::new(ItemStorageInfo { items: vec![], inventories: vec![limits] });
        assert_eq!(storage.insert_inventories(InventoryOwner::Block(1), &[1]), Err(ItemError::InventoryInvalidId));
        assert_eq!(storage.get_block_inventory(1, 0), None);
        let ids = storage.insert_inventories(InventoryOwner::Block(1), &[0, 0]).unwrap();
        let (a, extra) = (ids[0], ids[1]);
        let b = storage.insert_inventories(InventoryOwner::Entity(1), &[0]).unwrap()[0];
        assert_eq!(storage.insert_inventories(InventoryOwner::Block(1), &[0]), Err(ItemError::InventoryConflict));
        assert_eq!(storage.inventories.len(), 3);
        assert_eq!(storage.get_block_inventory(1, 0), Some(a));
        assert_eq!(storage.get_entity_inventory(1, 0), Some(b));
        assert_eq!(storage.get_block_inventory(1, 1), Some(extra));
        assert_eq!(storage.get_block_inventory(1, 2), None);
        storage.remove_inventories(InventoryOwner::Entity(99)).unwrap();
        storage.remove_inventories(InventoryOwner::Block(1)).unwrap();
        assert_eq!(storage.inventory_ids, [b]);
        assert_eq!(storage.id_index[b as usize], 0);
        assert!(storage.get_inventory(a).is_err());
        assert!(storage.get_inventory(extra).is_err());
        assert_eq!(storage.get_block_inventory(1, 0), None);
        assert_eq!(storage.get_inventory(b).unwrap().owner, InventoryOwner::Entity(1));
        storage.remove_inventories(InventoryOwner::Entity(1)).unwrap();
        assert_eq!(storage.get_entity_inventory(1, 0), None);
        let reused = storage.insert_inventories(InventoryOwner::Entity(1), &[0]).unwrap()[0];
        assert_eq!(reused, b);
        assert_eq!(storage.inventory_ids, [reused]);
        assert_eq!(storage.get_entity_inventory(1, 0), Some(reused));
    }
}