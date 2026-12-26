use ahash::{AHashMap, AHashSet};
use glam::*;

use super::{IRect2, Id, Intersects};

const SIZES: [i32; 3] = [8, 32, 128];
type Cells = AHashMap<IVec2, AHashSet<Id>>;

/// Each ID belongs to one cell containing the minimum corner of its bounds.
/// Queries return candidates; the caller checks the actual shape.
#[derive(Debug, Default)]
pub struct BroadTree {
    levels: [Cells; SIZES.len()],
    oversized: AHashSet<Id>,
}

fn location(rect: IRect2) -> Option<(usize, IVec2)> {
    let span = rect
        .min
        .x
        .abs_diff(rect.max.x)
        .max(rect.min.y.abs_diff(rect.max.y));
    let level = SIZES.iter().position(|&size| span < size as u32)?;
    Some((level, rect.min.div_euclid(IVec2::splat(SIZES[level]))))
}

impl BroadTree {
    pub fn insert(&mut self, rect: IRect2, id: Id) {
        if let Some((level, key)) = location(rect) {
            self.levels[level].entry(key).or_default().insert(id);
        } else {
            self.oversized.insert(id);
        }
    }

    pub fn remove(&mut self, rect: IRect2, id: Id) {
        if let Some((level, key)) = location(rect) {
            let cells = &mut self.levels[level];
            if let Some(ids) = cells.get_mut(&key) {
                ids.remove(&id);
                if ids.is_empty() {
                    cells.remove(&key);
                }
            }
        } else {
            self.oversized.remove(&id);
        }
    }

    pub fn update(&mut self, old: IRect2, new: IRect2, id: Id) {
        if location(old) != location(new) {
            self.remove(old, id);
            self.insert(new, id);
        }
    }

    pub fn find_point(&self, point: IVec2) -> impl Iterator<Item = &Id> {
        self.find_rect(IRect2::new(point, point))
    }

    pub fn find_rect(&self, rect: IRect2) -> impl Iterator<Item = &Id> {
        self.levels
            .iter()
            .zip(SIZES)
            .flat_map(move |(cells, size)| {
                // An intersecting object's minimum can be up to size - 1 units earlier.
                let min = rect
                    .min
                    .saturating_sub(IVec2::splat(size - 1))
                    .div_euclid(IVec2::splat(size));
                let max = rect.max.div_euclid(IVec2::splat(size));
                let range = IRect2::new(min, max);
                let count =
                    (u64::from(min.x.abs_diff(max.x)) + 1) * (u64::from(min.y.abs_diff(max.y)) + 1);
                let scan = count > cells.len() as u64;
                let coords =
                    (min.y..=max.y).flat_map(move |y| (min.x..=max.x).map(move |x| ivec2(x, y)));
                cells
                    .iter()
                    .take(if scan { cells.len() } else { 0 })
                    .filter_map(move |(key, ids)| range.intersects(key).then_some(ids))
                    .chain(
                        coords
                            .take(if scan { 0 } else { usize::MAX })
                            .filter_map(|key| cells.get(&key)),
                    )
                    .flatten()
            })
            .chain(&self.oversized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclusive_edges_and_unique_results_across_levels() {
        let mut tree = BroadTree::default();
        let all = IRect2::new(IVec2::MIN, IVec2::MAX);
        for (id, span) in [7, 8, 31, 32, 127, 128].into_iter().enumerate() {
            let rect = IRect2::new(IVec2::splat(-span), IVec2::ZERO);
            let id = id as Id;
            tree.insert(rect, id);
            assert!(tree.find_point(IVec2::ZERO).copied().eq([id]));
            assert!(tree.find_rect(all).copied().eq([id]));
            tree.remove(rect, id);
            assert!(tree.levels.iter().all(|cells| cells.is_empty()));
            assert!(tree.oversized.is_empty());
        }
    }

    #[test]
    fn dense_lookup_and_level_change() {
        let mut tree = BroadTree::default();
        for x in 0..16 {
            let min = ivec2(x * 8 - 1, -1);
            tree.insert(IRect2::new(min, min + IVec2::ONE), x as Id);
        }
        assert!(tree.find_point(IVec2::ZERO).any(|&id| id == 0));
        let new = IRect2::new(IVec2::splat(128), IVec2::splat(144));
        tree.update(IRect2::new(IVec2::NEG_ONE, IVec2::ZERO), new, 0);
        assert!(!tree.find_point(IVec2::ZERO).any(|&id| id == 0));
        assert!(tree.find_point(new.max).copied().eq([0]));
    }
}
