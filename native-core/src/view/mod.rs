pub use block::*;
pub use entity::*;
pub use tile::*;

mod block;
mod entity;
mod tile;

const ATLAS_WIDTH: u32 = 1024;
const ATLAS_PADDING: u32 = 1;
pub const MAX_SPRITE_FRAME_SIZE: u32 = ATLAS_WIDTH - 2 * ATLAS_PADDING;
