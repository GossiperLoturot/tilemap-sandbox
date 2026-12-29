use godot::prelude::*;
use native_core as core;

use crate::addon::{equipment, selection};

// Immutable Godot records, constructed only by the extension.
macro_rules! record {
    ($name:ident, $($key:ident: $ty:ty),+) => {
        #[derive(GodotClass)]
        #[class(no_init)]
        pub struct $name {
            $(#[var(no_set)] pub $key: $ty),+
        }
        impl $name {
            pub fn make($($key: $ty),+) -> Gd<Self> {
                Gd::from_object(Self { $($key),+ })
            }
        }
    }
}

pub fn stacks(items: &[core::dataflow::ItemStack]) -> Array<Gd<ItemStack>> {
    items
        .iter()
        .map(|x| ItemStack::make(x.archetype_id as i64, x.amount as i64))
        .collect()
}

record!(ActionResult, success: bool, error_code: i64, message: GString);
record!(TransferResult, success: bool, error_code: i64, message: GString, transferred_amount: i64);
record!(LineResult, success: bool, error_code: i64, message: GString, line_id: i64);
record!(ItemInfo, item_id: i64, title: GString, image: GString, description: GString);
record!(BlockInfo, block_type_id: i64, item_id: i64, title: GString, footprint: Vector2i, role: GString, belt: bool, input: bool, output: bool);
record!(RecipeInfo, recipe_id: i64, inputs: Array<Gd<ItemStack>>, outputs: Array<Gd<ItemStack>>, ticks: i64, machine: i64, craft_score: i64);
record!(ItemStack, item_id: i64, amount: i64);
record!(SelectionInfo, title: GString, rect: Rect2, harvestable: bool);
record!(EquipmentInfo, block_type_id: i64, cell: Vector2i, enabled: bool, status: GString, elapsed: i64, ticks: i64, slots: VarDictionary);
record!(LineInfo, line_id: i64, path: PackedVector2Array, progress: f32, blocked: bool);
record!(CraftPreview, recipe_id: i64, can_craft: bool, error_code: i64, message: GString, score: i64, score_limit: i64, required_items: Array<Gd<ItemStack>>, required_machines: PackedInt32Array, outputs: Array<Gd<ItemStack>>);
record!(EquipmentState, cell: Vector2i, block_type_id: i64, status: GString);

#[derive(GodotClass)]
#[class(no_init)]
pub struct ErrorCode {}

#[godot_api]
impl ErrorCode {
    #[constant]
    pub const OK: i64 = 0;
    #[constant]
    pub const NOT_INITIALIZED: i64 = 1;
    #[constant]
    pub const INVALID_ARGUMENT: i64 = 2;
    #[constant]
    pub const NOT_FOUND: i64 = 3;
    #[constant]
    pub const ALREADY_EXISTS: i64 = 4;
    #[constant]
    pub const INSUFFICIENT_ITEMS: i64 = 5;
    #[constant]
    pub const INVENTORY_FULL: i64 = 6;
    #[constant]
    pub const PLACEMENT_BLOCKED: i64 = 7;
    #[constant]
    pub const INVALID_CONNECTION: i64 = 8;
    #[constant]
    pub const INVALID_OPERATION: i64 = 9;
    #[constant]
    pub const CONTENT_ERROR: i64 = 10;
    #[constant]
    pub const INTERNAL_ERROR: i64 = 11;
    #[constant]
    pub const MACHINE_UNAVAILABLE: i64 = 12;
    #[constant]
    pub const CRAFT_SCORE_EXCEEDED: i64 = 13;
    #[constant]
    pub const AUTO_SUPPLIED: i64 = 14;
    #[constant]
    pub const CYCLIC_RECIPE: i64 = 15;
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct SelectionMode {}

#[godot_api]
impl SelectionMode {
    #[constant]
    pub const NONE: i64 = 0;
    #[constant]
    pub const TILE: i64 = selection::SelectionMode::Tile as i64;
    #[constant]
    pub const BLOCK: i64 = selection::SelectionMode::Block as i64;
    #[constant]
    pub const ENTITY: i64 = selection::SelectionMode::Entity as i64;
    #[constant]
    pub const COUNT: i64 = 4;
}

#[derive(GodotClass)]
#[class(no_init)]
pub struct InventorySlot {}

#[godot_api]
impl InventorySlot {
    #[constant]
    pub const INPUT: i64 = equipment::INPUT as i64;
    #[constant]
    pub const PROCESSING: i64 = equipment::PROCESSING as i64;
    #[constant]
    pub const OUTPUT: i64 = equipment::OUTPUT as i64;
    #[constant]
    pub const COUNT: i64 = 3;
}
