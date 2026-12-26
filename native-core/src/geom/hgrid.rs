use glam::*;

use super::*;

const BLOCK_SIZE: i32 = 8;
const CHUNK_SIZE: i32 = 32;
const DIV_SIZE: i32 = CHUNK_SIZE / BLOCK_SIZE;
const OVERSIZED: u32 = 128;
const BLOCK_LEN: usize = (1 + DIV_SIZE * DIV_SIZE) as usize;

#[inline]
fn encode_coord(coord: IVec2) -> u64 {
    (coord.x as u32 as u64) << 32 | coord.y as u32 as u64
}

#[inline]
fn decode_coord(key: u64) -> IVec2 {
    IVec2::new((key >> 32) as i32, key as i32)
}

#[derive(Debug)]
struct Cell<T> {
    ids: Vec<u64>,
    values: Vec<T>,
}

impl<T> Default for Cell<T> {
    fn default() -> Self {
        Self {
            ids: Default::default(),
            values: Default::default(),
        }
    }
}

impl<T> Cell<T> {
    #[inline]
    fn insert(&mut self, id: u64, value: T) -> usize {
        let local_id = self.ids.len();
        self.ids.push(id);
        self.values.push(value);
        local_id
    }

    #[inline]
    fn remove(&mut self, local_id: usize) -> Option<u64> {
        self.ids.swap_remove(local_id);
        self.values.swap_remove(local_id);
        self.ids.get(local_id).copied()
    }

    #[inline]
    fn iter(&self) -> impl Iterator<Item = (&u64, &T)> {
        Iterator::zip(self.ids.iter(), self.values.iter())
    }
}

#[derive(Debug, Clone, Copy)]
struct Address {
    // None identifies the separate cell for oversized objects.
    cell_address: Option<(u64, u8)>,
    local_id: usize,
}

#[derive(Debug)]
pub struct HGrid<T> {
    cells: ahash::AHashMap<u64, [Cell<T>; BLOCK_LEN]>,
    oversized: Cell<T>,
    id_index: Vec<Option<Address>>,
    block_extent: IVec2,
    chunk_extent: IVec2,
}

impl<T> Default for HGrid<T> {
    fn default() -> Self {
        Self {
            cells: Default::default(),
            oversized: Default::default(),
            id_index: Default::default(),
            block_extent: IVec2::ZERO,
            chunk_extent: IVec2::ZERO,
        }
    }
}

impl<T> HGrid<T> {
    // Each object belongs to the cell containing its minimum corner.
    #[inline]
    fn find_cell_address(rect: IRect2) -> Option<(u64, u8)> {
        let size = rect
            .min
            .x
            .abs_diff(rect.max.x)
            .max(rect.min.y.abs_diff(rect.max.y));
        if size >= OVERSIZED {
            return None;
        }
        let coord = rect.min.div_euclid(IVec2::splat(CHUNK_SIZE));
        let cell_id = if size < BLOCK_SIZE as u32 {
            let local = rect.min.div_euclid(IVec2::splat(BLOCK_SIZE)) - coord * DIV_SIZE;
            1 + local.x + local.y * DIV_SIZE
        } else {
            0
        };
        Some((encode_coord(coord), cell_id as u8))
    }

    /// IDs are dense Slab indices. Reinserting an ID updates its cached value.
    pub fn insert(&mut self, rect: IRect2, id: u64, value: T) {
        let cell_address = Self::find_cell_address(rect);
        assert!(id < usize::MAX as u64, "capacity overflow");
        let id_idx = id as usize;
        if id_idx >= self.id_index.len() {
            self.id_index.resize(id_idx + 1, None);
        }
        if self.id_index[id_idx].is_some_and(|address| address.cell_address != cell_address) {
            self.remove(id);
        }

        let cell = match cell_address {
            Some((chunk_key, 0)) => {
                self.chunk_extent = self.chunk_extent.max(rect.size());
                &mut self.cells.entry(chunk_key).or_default()[0]
            }
            Some((chunk_key, cell_id)) => {
                self.block_extent = self.block_extent.max(rect.size());
                &mut self.cells.entry(chunk_key).or_default()[usize::from(cell_id)]
            }
            None => &mut self.oversized,
        };
        if let Some(address) = self.id_index[id_idx] {
            cell.values[address.local_id] = value;
        } else {
            let local_id = cell.insert(id, value);
            self.id_index[id_idx] = Some(Address {
                cell_address,
                local_id,
            });
        }
    }

    pub fn remove(&mut self, id: u64) {
        assert!(id <= usize::MAX as u64, "ID overflow");
        let id_idx = id as usize;
        let Some(address) = self.id_index.get_mut(id_idx).and_then(Option::take) else {
            return;
        };
        let moved_id = match address.cell_address {
            Some((chunk_key, cell_id)) => {
                let cells = self
                    .cells
                    .get_mut(&chunk_key)
                    .expect("indexed chunk must exist");
                let cell = &mut cells[usize::from(cell_id)];
                let moved_id = cell.remove(address.local_id);
                if cell.ids.is_empty() && cells.iter().all(|cell| cell.ids.is_empty()) {
                    self.cells.remove(&chunk_key);
                    if self.cells.is_empty() {
                        self.chunk_extent = IVec2::ZERO;
                        self.block_extent = IVec2::ZERO;
                    }
                }
                moved_id
            }
            None => self.oversized.remove(address.local_id),
        };
        if let Some(id) = moved_id {
            self.id_index[id as usize] = Some(address);
        }
    }

    /// Whether the object's storage cell changes. Always insert the updated
    /// value after a move, even when it stays in the same cell.
    #[inline]
    pub fn check_move(&self, rect: IRect2, new_rect: IRect2) -> bool {
        Self::find_cell_address(rect) != Self::find_cell_address(new_rect)
    }

    /// Returns candidates. The caller checks the exact shape.
    pub fn find(&self, rect: IRect2) -> impl Iterator<Item = (&u64, &T)> {
        // Expand toward possible origins instead of duplicating entries across boundaries.
        let extent = self.block_extent.max(self.chunk_extent);
        let min = rect
            .min
            .saturating_sub(extent)
            .div_euclid(IVec2::splat(CHUNK_SIZE));
        let max = rect.max.div_euclid(IVec2::splat(CHUNK_SIZE));
        let block_min = rect
            .min
            .saturating_sub(self.block_extent)
            .div_euclid(IVec2::splat(BLOCK_SIZE));
        let block_max = rect.max.div_euclid(IVec2::splat(BLOCK_SIZE));

        // Bound work for very wide queries over sparse maps.
        let count = (u64::from(min.x.abs_diff(max.x)) + 1) * (u64::from(min.y.abs_diff(max.y)) + 1);
        let scan = count > self.cells.len() as u64;
        let chunks = (min.y..=max.y).flat_map(move |y| {
            (min.x..=max.x).filter_map(move |x| {
                let coord = IVec2::new(x, y);
                self.cells
                    .get(&encode_coord(coord))
                    .map(|cells| (coord, cells))
            })
        });
        let allocated = self.cells.iter().filter_map(move |(&key, cells)| {
            let coord = decode_coord(key);
            IRect2::new(min, max)
                .intersects(&coord)
                .then_some((coord, cells))
        });

        chunks
            .take(if scan { 0 } else { usize::MAX })
            .chain(allocated.take(if scan { self.cells.len() } else { 0 }))
            .flat_map(move |(coord, [cell, cells @ ..])| {
                let min = (block_min - coord * DIV_SIZE).max(IVec2::ZERO);
                let max = (block_max - coord * DIV_SIZE).min(IVec2::splat(DIV_SIZE - 1));
                let cells_iter = (min.y..=max.y).flat_map(move |v| {
                    (min.x..=max.x).flat_map(move |u| cells[(u + v * DIV_SIZE) as usize].iter())
                });
                Iterator::chain(cell.iter(), cells_iter)
            })
            .chain(self.oversized.iter())
    }
}

#[derive(Debug, Default)]
pub struct SpatialData {
    pub collision_rect: Option<Rect2>,
    pub hint_rect: Rect2,
}

impl HGrid<SpatialData> {
    pub fn collisions(&self, rect: Rect2) -> impl Iterator<Item = &Id> {
        self.find(rect.floor().as_irect2())
            .filter_map(move |(id, data)| data.collision_rect?.intersects(&rect).then_some(id))
    }

    pub fn hints(&self, rect: Rect2) -> impl Iterator<Item = &Id> {
        self.find(rect.floor().as_irect2())
            .filter_map(move |(id, data)| data.hint_rect.intersects(&rect).then_some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_move_refreshes_both_shapes() {
        let mut grid = HGrid::<SpatialData>::default();
        let old = IRect2::new(IVec2::ZERO, IVec2::splat(150));
        let new = old + IVec2::splat(200);
        let data = |rect: IRect2| SpatialData {
            collision_rect: Some(Rect2::new(rect.min.as_vec2(), rect.min.as_vec2())),
            hint_rect: Rect2::new(rect.min.as_vec2(), rect.max.as_vec2()),
        };
        grid.insert(old, 7, data(old));
        grid.insert(new, 7, data(new));
        assert!(grid.hints(data(old).hint_rect).next().is_none());
        assert!(grid.collisions(data(old).hint_rect).next().is_none());
        assert!(grid.collisions(data(new).hint_rect).copied().eq([7]));
        assert!(grid.hints(data(new).hint_rect).copied().eq([7]));
        grid.remove(7);
        assert!(grid.hints(data(new).hint_rect).next().is_none());
    }

    #[test]
    fn move_within_cell_refreshes_data_before_crossing_chunk() {
        let mut grid = HGrid::<SpatialData>::default();
        let bounds = |x| IRect2::new(ivec2(x, 0), ivec2(x + 1, 1));
        let data = |x: i32| SpatialData {
            collision_rect: None,
            hint_rect: Rect2::new(vec2(x as f32, 0.0), vec2(x as f32 + 1.0, 1.0)),
        };
        grid.insert(bounds(-3), 0, data(-3));
        assert!(!grid.check_move(bounds(-3), bounds(-1)));
        grid.insert(bounds(-1), 0, data(-1));
        assert!(grid.hints(data(-3).hint_rect).next().is_none());
        assert!(grid.hints(data(0).hint_rect).copied().eq([0]));
        assert!(grid.check_move(bounds(-1), bounds(0)));
        grid.insert(bounds(0), 0, data(0));
        assert!(grid.hints(data(0).hint_rect).copied().eq([0]));
        assert_eq!(grid.cells.len(), 1);
    }

    #[test]
    fn same_cell_update_replaces_data_without_duplicate_ids() {
        let mut grid = HGrid::default();
        let rect = IRect2::default();
        grid.insert(rect, 0, 12);
        grid.insert(rect, 0, 34);
        assert!(grid.find(rect).eq([(&0, &34)]));
        grid.remove(0);
        assert!(grid.cells.is_empty());
    }

    #[test]
    fn inclusive_edges_and_unique_results_across_levels() {
        let mut grid = HGrid::default();
        let all = IRect2::new(IVec2::MIN, IVec2::MAX);
        for (id, span) in [7, 8, 31, 32, 127, 128].into_iter().enumerate() {
            let rect = IRect2::new(IVec2::splat(-span), IVec2::ZERO);
            let id = id as Id;
            grid.insert(rect, id, ());
            assert!(grid.find(IRect2::default()).map(|(&id, ())| id).eq([id]));
            assert!(grid.find(all).map(|(&id, ())| id).eq([id]));
            grid.remove(id);
            assert!(grid.find(all).next().is_none());
        }
    }

    #[test]
    fn dense_lookup_and_level_change() {
        let mut grid = HGrid::default();
        for x in 0..16 {
            let min = ivec2(x * 8 - 1, -1);
            grid.insert(IRect2::new(min, min + IVec2::ONE), x as Id, ());
        }
        assert!(grid.find(IRect2::default()).any(|(&id, ())| id == 0));
        let new = IRect2::new(IVec2::splat(128), IVec2::splat(144));
        grid.insert(new, 0, ());
        assert!(!grid.find(IRect2::default()).any(|(&id, ())| id == 0));
        assert!(
            grid.find(IRect2::new(new.max, new.max))
                .map(|(&id, ())| id)
                .eq([0])
        );
    }

    #[test]
    fn mixed_updates_match_brute_force() {
        let mut grid = HGrid::default();
        let mut expected = vec![None; 257];
        for step in 0..1600 {
            let id = (step * 31) % expected.len();
            let origin = ivec2(
                (step * 17 % 521) as i32 - 260,
                (step * 71 % 311) as i32 - 155,
            );
            if step % 11 == 0 {
                grid.remove(id as Id);
                expected[id] = None;
            } else {
                let span = [1, 7, 8, 31, 32, 127, 128][step % 7];
                let rect = IRect2::new(origin, origin + ivec2(span, span / 2));
                grid.insert(rect, id as Id, rect);
                expected[id] = Some(rect);
            }
            let radius = [0, 1, 8, 32, 512][step % 5];
            let query = IRect2::new(origin - radius, origin + radius);
            let mut actual: Vec<_> = grid
                .find(query)
                .filter_map(|(&key, area)| area.intersects(&query).then_some(key as usize))
                .collect();
            actual.sort_unstable();
            let matching = expected.iter().enumerate().filter_map(|(key, area)| {
                area.is_some_and(|a| a.intersects(&query)).then_some(key)
            });
            assert!(actual.into_iter().eq(matching), "step {step}");
        }
    }

    #[test]
    fn swapped_entry_can_be_updated_removed_and_reused() {
        let mut grid = HGrid::default();
        let rect = IRect2::default();
        for id in 0..3 {
            grid.insert(rect, id, id);
        }
        grid.remove(1);
        grid.insert(rect, 2, 100);
        assert!(grid.find(rect).eq([(&0, &0), (&2, &100)]));
        grid.remove(2);
        grid.insert(rect, 1, 101);
        grid.remove(0);
        grid.remove(1);
        assert!(grid.cells.is_empty());
    }
}
