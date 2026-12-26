use glam::*;

use super::*;

pub type Id = u64;

const BLOCK_SIZE: i32 = 32;
const BLOCK_LEN: usize = (BLOCK_SIZE * BLOCK_SIZE) as usize;

#[inline]
fn encode_coord(coord: IVec2) -> u64 {
    (coord.x as u32 as u64) << 32 | coord.y as u32 as u64
}

#[derive(Debug, Default)]
pub struct SpatialIndex {
    pages: ahash::AHashMap<u64, [Option<Id>; BLOCK_LEN]>,
}

impl SpatialIndex {
    pub fn insert(&mut self, rect: IRect2, value: Id) {
        let min = rect.min.div_euclid(IVec2::splat(BLOCK_SIZE));
        let max = rect.max.div_euclid(IVec2::splat(BLOCK_SIZE));

        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let coord = IVec2::new(x, y);
                let pages = self.pages.entry(encode_coord(coord)).or_insert_with(|| [None; BLOCK_LEN]);
                let min = (rect.min - coord * BLOCK_SIZE).clamp(IVec2::ZERO, IVec2::splat(BLOCK_SIZE - 1));
                let max = (rect.max - coord * BLOCK_SIZE).clamp(IVec2::ZERO, IVec2::splat(BLOCK_SIZE - 1));
                for v in min.y..=max.y {
                    for u in min.x..=max.x {
                        pages[(u + v * BLOCK_SIZE) as usize] = Some(value);
                    }
                }
            }
        }
    }

    pub fn remove(&mut self, rect: IRect2) {
        let min = rect.min.div_euclid(IVec2::splat(BLOCK_SIZE));
        let max = rect.max.div_euclid(IVec2::splat(BLOCK_SIZE));

        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let coord = IVec2::new(x, y);
                if let Some(pages) = self.pages.get_mut(&encode_coord(coord)) {
                    let min = (rect.min - coord * BLOCK_SIZE).clamp(IVec2::ZERO, IVec2::splat(BLOCK_SIZE - 1));
                    let max = (rect.max - coord * BLOCK_SIZE).clamp(IVec2::ZERO, IVec2::splat(BLOCK_SIZE - 1));
                    for v in min.y..=max.y {
                        for u in min.x..=max.x {
                            pages[(u + v * BLOCK_SIZE) as usize] = None;
                        }
                    }
                }
            }
        }
    }

    pub fn find_point(&self, point: IVec2) -> Option<&Id> {
        let coord = point.div_euclid(IVec2::splat(BLOCK_SIZE));
        let page = self.pages.get(&encode_coord(coord))?;
        let coord = (point - coord * BLOCK_SIZE).clamp(IVec2::ZERO, IVec2::splat(BLOCK_SIZE - 1));
        page[(coord.x + coord.y * BLOCK_SIZE) as usize].as_ref()
    }

    /// Returns each ID once when each ID occupies a single solid rectangle.
    pub fn find_rect(&self, rect: IRect2) -> impl Iterator<Item = &Id> {
        let min = rect.min.div_euclid(IVec2::splat(BLOCK_SIZE));
        let max = rect.max.div_euclid(IVec2::splat(BLOCK_SIZE));

        (min.y..=max.y).flat_map(move |y| {
            (min.x..=max.x).filter_map(move |x| {
                let coord = IVec2::new(x, y);
                self.pages.get(&encode_coord(coord)).map(|page| (coord, page))
            })
        })
            .flat_map(move |(coord, page)| {
                let origin = coord * BLOCK_SIZE;
                let start = rect.min.max(origin) - origin;
                let end = rect.max.min(origin + IVec2::splat(BLOCK_SIZE - 1)) - origin;
                let left = (coord.x > min.x)
                    .then(|| self.pages.get(&encode_coord(coord - IVec2::X))).flatten();
                let above = (coord.y > min.y)
                    .then(|| self.pages.get(&encode_coord(coord - IVec2::Y))).flatten();

                (start.y..=end.y).flat_map(move |v| {
                    let row = (v * BLOCK_SIZE) as usize;
                    let left_id = left.and_then(|p| p[row + BLOCK_SIZE as usize - 1]);
                    let upper = if v > start.y {
                        Some(&page[row - BLOCK_SIZE as usize..row])
                    } else {
                        above.map(|p| &p[BLOCK_LEN - BLOCK_SIZE as usize..])
                    };
                    let first = start.x as usize;
                    let cells = &page[row + first..=row + end.x as usize];
                    // Only the clipped top-left cell has no matching neighbor on the left or above.
                    cells.iter().enumerate().filter_map(move |(i, cell)| {
                        let id = cell.as_ref()?;
                        let previous = if i == 0 { left_id } else { cells[i - 1] };
                        if previous == Some(*id) || upper.is_some_and(|p| p[first + i] == Some(*id)) {
                            return None;
                        }
                        Some(id)
                    })
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_rectangles_across_pages_are_unique() {
        let mut index = SpatialIndex::default();
        let bounds = IRect2::new(IVec2::splat(-65), IVec2::splat(65));
        index.insert(bounds, 0);
        for query in [
            bounds,
            IRect2::new(IVec2::splat(-1), IVec2::ONE),
            IRect2::new(IVec2::ZERO, IVec2::splat(32)),
            IRect2::new(ivec2(-64, 7), ivec2(48, 7)),
            IRect2::new(ivec2(8, -55), ivec2(8, 38)),
            IRect2::new(ivec2(40, 50), ivec2(40, 50)),
        ] {
            assert!(index.find_rect(query).copied().eq([0]), "{query:?}");
        }
    }

    #[test]
    fn tiled_rectangles_match_exact_intersections() {
        let mut index = SpatialIndex::default();
        let mut blocks = Vec::new();
        for y in -5..5 {
            for x in -5..5 {
                let min = ivec2(x * 17, y * 13);
                let rect = IRect2::new(min, min + ivec2(16, 12));
                index.insert(rect, blocks.len() as Id);
                blocks.push(rect);
            }
        }
        for i in 0..256 {
            let min = ivec2(i * 31 % 193 - 96, i * 47 % 163 - 81);
            let query = IRect2::new(min, min + ivec2(i % 73, i % 89));
            let mut hits: Vec<_> = index.find_rect(query).copied().collect();
            hits.sort_unstable();
            let expected = blocks.iter().enumerate()
                .filter_map(|(id, rect)| rect.intersects(&query).then_some(id as Id));
            assert!(hits.into_iter().eq(expected), "{query:?}");
        }
    }

    #[test]
    fn adjacent_ids_and_gaps_do_not_hide_hits() {
        let mut index = SpatialIndex::default();
        let query = IRect2::new(ivec2(-3, -3), ivec2(35, 35));
        assert!(index.find_rect(query).next().is_none());
        for (id, min, max) in [
            (1, ivec2(-5, -2), ivec2(-1, 0)),
            (2, ivec2(0, -2), ivec2(0, 0)),
            (3, ivec2(0, 1), ivec2(0, 1)),
            (4, ivec2(31, 31), ivec2(36, 36)),
            (5, ivec2(32, 0), ivec2(32, 0)),
        ] {
            index.insert(IRect2::new(min, max), id);
        }
        let mut ids: Vec<_> = index.find_rect(query).copied().collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 3, 4, 5]);
    }
}
