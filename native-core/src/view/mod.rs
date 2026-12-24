pub use block::*;
pub use entity::*;
pub use tile::*;

mod block;
mod entity;
mod tile;

const SPRITE_ATLAS_WIDTH: u32 = 1024;
const SPRITE_ATLAS_PADDING: u32 = 1;
pub const MAX_SPRITE_FRAME_SIZE: u32 = SPRITE_ATLAS_WIDTH - 2 * SPRITE_ATLAS_PADDING;
