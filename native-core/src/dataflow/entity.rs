use glam::*;

use crate::geom::*;

pub type EntityId = u64;

#[inline]
fn encode_address(page_id: u32, local_id: u32) -> u64 {
    (page_id as u64) << 32 | local_id as u64
}

#[inline]
fn decode_address(address: u64) -> (u32, u32) {
    ((address >> 32) as u32, address as u32)
}

#[inline]
fn encode_coord(coord: IVec2) -> u64 {
    (coord.x as u32 as u64) << 32 | coord.y as u32 as u64
}

#[derive(Debug, Clone)]
pub struct EntityInfo {
    pub display_name: String,
    pub description: String,
    pub collision_rect: Option<Rect2>,
    pub hint_rect: Rect2,
    pub y_sorting: bool,
}

#[derive(Debug, Clone)]
pub struct EntityFieldInfo {
    pub entities: Vec<EntityInfo>,
}

#[derive(Debug, Clone)]
pub struct EntityArchetype {
    pub display_name: String,
    pub collision_rect: Option<Rect2>,
    pub hint_rect: Rect2,
    pub broad_rect: IRect2,
    pub y_sorting: bool,
}

impl EntityArchetype {
    #[inline]
    pub fn collision_rect(&self, coord: Vec2) -> Option<Rect2> {
        self.collision_rect.map(|rect| rect + coord)
    }

    #[inline]
    pub fn hint_rect(&self, coord: Vec2) -> Rect2 {
        self.hint_rect + coord
    }

    #[inline]
    pub fn broad_rect(&self, coord: Vec2) -> IRect2 {
        (self.broad_rect.as_rect2() + coord).trunc_over().as_irect2()
    }

    #[inline]
    fn spatial_data(&self, coord: Vec2) -> SpatialData {
        SpatialData {
            collision_rect: self.collision_rect(coord),
            hint_rect: self.hint_rect(coord),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Entity {
    pub coord: Vec2,
    pub archetype_id: u16,
    pub variant: u16,
    pub tick: u32,
}

#[derive(Debug)]
pub struct EntityPage {
    pub version: u64,
    pub entities: Vec<Entity>,
    pub ids: Vec<EntityId>,
}

#[derive(Debug)]
pub struct EntityField {
    archetypes: Vec<EntityArchetype>,

    id_index: slab::Slab<u64>,
    pages: Vec<EntityPage>,

    coord_index: ahash::AHashMap<u64, u32>,
    hgrid: HGrid<SpatialData>,
}

impl EntityField {
    const PAGE_SIZE: u32 = 32;

    pub fn new(info: EntityFieldInfo) -> Self {
        let mut archetypes = vec![];

        assert!(info.entities.len() <= u16::MAX as usize + 1, "capacity overflow");
        for entity in info.entities {
            let mut broad_rect = IRect2::new(IVec2::MAX, IVec2::MIN);

            if let Some(rect) = &entity.collision_rect {
                if rect.size().x < 0.0 || rect.size().y < 0.0 {
                    panic!("collision size must be non-negative");
                }
                broad_rect = broad_rect.maximum(rect.trunc_over().as_irect2());
            }

            if entity.hint_rect.size().x < 0.0 || entity.hint_rect.size().y < 0.0 {
                panic!("hint size must be non-negative");
            }
            broad_rect = broad_rect.maximum(entity.hint_rect.trunc_over().as_irect2());

            archetypes.push(EntityArchetype {
                display_name: entity.display_name,
                collision_rect: entity.collision_rect,
                hint_rect: entity.hint_rect,
                broad_rect,
                y_sorting: entity.y_sorting,
            });
        }

        Self {
            archetypes,
            pages: Default::default(),
            coord_index: Default::default(),
            hgrid: HGrid::default(),
            id_index: Default::default(),
        }
    }

    #[inline]
    fn alloc_page(&mut self, coord: Vec2) -> u32 {
        let page_coord = Self::find_page_coord(coord);
        let page_key = encode_coord(page_coord);

        if let Some(page_id) = self.coord_index.get(&page_key) {
            *page_id
        } else {
            assert!(self.pages.len() <= u32::MAX as usize, "capacity overflow");
            let page_id = self.pages.len() as u32;
            self.pages.push(EntityPage {
                version: Default::default(),
                entities: Default::default(),
                ids: Default::default(),
            });
            self.coord_index.insert(page_key, page_id);
            page_id
        }
    }

    pub fn insert(&mut self, entity: Entity) -> Result<EntityId, EntityError> {
        let page_id = self.alloc_page(entity.coord);

        // check by spatial features
        let archetype = self.archetypes.get(entity.archetype_id as usize).ok_or(EntityError::InvalidId)?;

        let page = self.pages.get_mut(page_id as usize).unwrap();
        assert!(page.entities.len() <= u32::MAX as usize, "capacity overflow");
        let local_id = page.entities.len() as u32;
        let address = encode_address(page_id, local_id);
        let id = self.id_index.insert(address) as u64;

        self.hgrid.insert(archetype.broad_rect(entity.coord), id, archetype.spatial_data(entity.coord));
        page.entities.push(entity);
        page.ids.push(id);
        page.version += 1;
        Ok(id)
    }

    pub fn remove(&mut self, id: EntityId) -> Result<Entity, EntityError> {
        let address = self.id_index.try_remove(id as usize).ok_or(EntityError::NotFound)?;
        let (page_id, local_id) = decode_address(address);

        let page = self.pages.get_mut(page_id as usize).unwrap();
        let entity = page.entities.swap_remove(local_id as usize);
        let _ = page.ids.swap_remove(local_id as usize);

        if let Some(id) = page.ids.get(local_id as usize) {
            *self.id_index.get_mut(*id as usize).unwrap() = address;
        }

        self.hgrid.remove(id);
        page.version += 1;
        Ok(entity)
    }

    pub fn modify_variant(&mut self, id: EntityId, variant: u16) -> Result<(), EntityError> {
        let address = *self.id_index.get(id as usize).ok_or(EntityError::NotFound)?;
        let (page_id, local_id) = decode_address(address);

        let page = self.pages.get_mut(page_id as usize).unwrap();
        let entity = page.entities.get_mut(local_id as usize).unwrap();
        if entity.variant != variant {
            entity.variant = variant;
            page.version += 1;
        }
        Ok(())
    }

    pub fn modify_tick(&mut self, id: EntityId, tick: u32) -> Result<(), EntityError> {
        let address = *self.id_index.get(id as usize).ok_or(EntityError::NotFound)?;
        let (page_id, local_id) = decode_address(address);

        let page = self.pages.get_mut(page_id as usize).unwrap();
        let entity = page.entities.get_mut(local_id as usize).unwrap();
        if entity.tick != tick {
            entity.tick = tick;
            page.version += 1;
        }
        Ok(())
    }

    pub fn r#move(&mut self, id: EntityId, new_coord: Vec2) -> Result<EntityId, EntityError> {
        let address = *self.id_index.get(id as usize).ok_or(EntityError::NotFound)?;
        let (page_id, local_id) = decode_address(address);

        let page = self.pages.get(page_id as usize).unwrap();
        let entity = page.entities.get(local_id as usize).unwrap();
        if entity.coord == new_coord {
            return Ok(id);
        }

        let archetype = &self.archetypes[entity.archetype_id as usize];
        self.hgrid.insert(archetype.broad_rect(new_coord), id, archetype.spatial_data(new_coord));

        // move owner
        let page_coord = Self::find_page_coord(entity.coord);
        let new_page_coord = Self::find_page_coord(new_coord);
        if page_coord != new_page_coord {
            let page = self.pages.get_mut(page_id as usize).unwrap();
            let entity = page.entities.swap_remove(local_id as usize);
            let _ = page.ids.swap_remove(local_id as usize);

            if let Some(id) = page.ids.get(local_id as usize) {
                *self.id_index.get_mut(*id as usize).unwrap() = address;
            }
            page.version += 1;

            let new_page_id = self.alloc_page(new_coord);

            let new_page = self.pages.get_mut(new_page_id as usize).unwrap();
            assert!(new_page.entities.len() <= u32::MAX as usize, "capacity overflow");
            let new_local_id = new_page.entities.len() as u32;
            let new_address = encode_address(new_page_id, new_local_id);
            *self.id_index.get_mut(id as usize).unwrap() = new_address;

            new_page.entities.push(Entity { coord: new_coord, ..entity });
            new_page.ids.push(id);
            new_page.version += 1;
        } else {
            let page = self.pages.get_mut(page_id as usize).unwrap();
            let entity = page.entities.get_mut(local_id as usize).unwrap();
            entity.coord = new_coord;
            page.version += 1;
        }
        Ok(id)
    }

    #[inline]
    pub fn get(&self, id: EntityId) -> Result<&Entity, EntityError> {
        let address = *self.id_index.get(id as usize).ok_or(EntityError::NotFound)?;
        let (page_id, local_id) = decode_address(address);

        let page = self.pages.get(page_id as usize).unwrap();
        let entity = page.entities.get(local_id as usize).unwrap();

        Ok(entity)
    }

    // archetype

    #[inline]
    pub fn get_archetype(&self, archetype_id: u16) -> Result<&EntityArchetype, EntityError> {
        self.archetypes.get(archetype_id as usize).ok_or(EntityError::InvalidId)
    }

    // transfer page data

    #[inline]
    pub fn find_page_coord(coord: Vec2) -> IVec2 {
        coord.div_euclid(Vec2::splat(Self::PAGE_SIZE as f32)).as_ivec2()
    }

    #[inline]
    pub fn get_page(&self, page_coord: IVec2) -> Result<&EntityPage, EntityError> {
        let page_key = encode_coord(page_coord);
        let page_id = *self.coord_index.get(&page_key).ok_or(EntityError::NotFound)?;
        let page = self.pages.get(page_id as usize).unwrap();
        Ok(page)
    }

    // collision features

    #[inline]
    pub fn find_with_collision_point(&self, point: Vec2) -> impl Iterator<Item = &EntityId> {
        self.find_with_collision_rect(Rect2::new(point, point))
    }

    #[inline]
    pub fn find_with_collision_rect(&self, rect: Rect2) -> impl Iterator<Item = &EntityId> {
        self.hgrid.collisions(rect)
    }

    // hint features

    #[inline]
    pub fn find_with_hint_point(&self, point: Vec2) -> impl Iterator<Item = &EntityId> {
        self.find_with_hint_rect(Rect2::new(point, point))
    }

    #[inline]
    pub fn find_with_hint_rect(&self, rect: Rect2) -> impl Iterator<Item = &EntityId> {
        self.hgrid.hints(rect)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityError {
    NotFound,
    Conflict,
    InvalidId,
}

impl std::fmt::Display for EntityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "not found error"),
            Self::Conflict => write!(f, "conflict error"),
            Self::InvalidId => write!(f, "invalid id error"),
        }
    }
}

impl std::error::Error for EntityError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entity_field() -> EntityField {
        EntityField::new(EntityFieldInfo {
            entities: vec![
                EntityInfo {
                    display_name: "entity_0".into(),
                    description: "entity_0_desc".into(),
                    collision_rect: Some(Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0))),
                    hint_rect: Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
                    y_sorting: false,
                },
                EntityInfo {
                    display_name: "entity_1".into(),
                    description: "entity_1_desc".into(),
                    collision_rect: Some(Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0))),
                    hint_rect: Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
                    y_sorting: false,
                },
            ],
        })
    }

    #[test]
    #[should_panic]
    fn entity_field_with_invalid_collision() {
        EntityField::new(EntityFieldInfo {
            entities: vec![EntityInfo {
                display_name: "entity_0".into(),
                description: "entity_0_desc".into(),
                collision_rect: Some(Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(-1.0, -1.0))),
                hint_rect: Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
                y_sorting: false,
            }],
        });
    }

    #[test]
    #[should_panic]
    fn entity_field_with_invalid_hint() {
        EntityField::new(EntityFieldInfo {
            entities: vec![EntityInfo {
                display_name: "entity_0".into(),
                description: "entity_0_desc".into(),
                collision_rect: Some(Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0))),
                hint_rect: Rect2::new(Vec2::new(0.0, 0.0), Vec2::new(-1.0, -1.0)),
                y_sorting: false,
            }],
        });
    }

    #[test]
    fn crud_entity() {
        let mut field = make_entity_field();

        let id = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();

        let entity = field.get(id).unwrap();
        assert_eq!(entity.archetype_id, 1);
        assert_eq!(entity.coord, Vec2::new(-1.0, 3.0));

        let entity = field.remove(id).unwrap();
        assert_eq!(entity.archetype_id, 1);
        assert_eq!(entity.coord, Vec2::new(-1.0, 3.0));

        assert_eq!(field.get(id).unwrap_err(), EntityError::NotFound);
        assert_eq!(field.remove(id).unwrap_err(), EntityError::NotFound);
    }

    #[test]
    fn insert_entity_with_invalid() {
        let mut field = make_entity_field();

        assert_eq!(
            field.insert(Entity {
                archetype_id: 2,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            }),
            Err(EntityError::InvalidId)
        );
    }

    #[test]
    fn unchanged_entity_keeps_page_version() {
        let mut field = make_entity_field();
        let id = field.insert(Entity::default()).unwrap();
        let version = field.pages[0].version;
        field.modify_variant(id, 0).unwrap();
        field.modify_tick(id, 0).unwrap();
        field.r#move(id, Vec2::ZERO).unwrap();
        assert_eq!(field.pages[0].version, version);
    }

    #[test]
    fn modify_entity() {
        let mut field = make_entity_field();

        let id = field
            .insert(Entity {
                archetype_id: 0,
                coord: Vec2::new(-1.0, 4.0),
                ..Default::default()
            })
            .unwrap();

        let entity = field.get(id).unwrap();
        assert_eq!(entity.archetype_id, 0);
        assert_eq!(entity.coord, Vec2::new(-1.0, 4.0));

        field.modify_variant(id, 1).unwrap();

        let entity = field.get(id).unwrap();
        assert_eq!(entity.archetype_id, 0);
        assert_eq!(entity.coord, Vec2::new(-1.0, 4.0));
        assert_eq!(entity.variant, 1);
    }

    #[test]
    fn modify_entity_with_invalid() {
        let mut field = make_entity_field();

        let id0 = field
            .insert(Entity {
                archetype_id: 0,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();
        let id1 = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 4.0),
                ..Default::default()
            })
            .unwrap();

        let entity = field.get(id0).unwrap();
        assert_eq!(entity.archetype_id, 0);
        assert_eq!(entity.coord, Vec2::new(-1.0, 3.0));

        field.remove(id1).unwrap();
        assert_eq!(field.modify_variant(id1, 1), Err(EntityError::NotFound));
        assert_eq!(field.get(id1).unwrap_err(), EntityError::NotFound);
    }

    #[test]
    fn move_entity() {
        let mut field = make_entity_field();

        let id = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();

        let id = field.r#move(id, Vec2::new(-1.0, 1000.0)).unwrap();

        let entity = field.get(id).unwrap();
        assert_eq!(entity.archetype_id, 1);
        assert_eq!(entity.coord, Vec2::new(-1.0, 1000.0));
    }

    #[test]
    fn overlapping_entities_move_and_remove_independently() {
        let mut field = make_entity_field();
        let a = field.insert(Entity::default()).unwrap();
        let b = field.insert(Entity::default()).unwrap();
        assert_eq!(field.find_with_collision_point(Vec2::ZERO).count(), 2);
        field.r#move(a, Vec2::splat(0.5)).unwrap();
        assert!(field.find_with_hint_point(Vec2::ZERO).copied().eq([b]));
        field.remove(a).unwrap();
        assert!(field.find_with_collision_point(Vec2::ONE).copied().eq([b]));
        field.r#move(b, Vec2::splat(-128.5)).unwrap();
        assert!(field.find_with_hint_point(Vec2::ONE).next().is_none());
        assert!(field.find_with_hint_point(Vec2::splat(-128.0)).copied().eq([b]));
    }

    #[test]
    fn rounded_edges_remain_searchable_after_insert_and_move() {
        let mut field = make_entity_field();
        let start = vec2(8.0_f32.next_down(), 0.0);
        let id = field.insert(Entity { coord: start, ..Default::default() }).unwrap();
        for boundary in [8.0_f32, 32.0] {
            if boundary == 32.0 {
                field.r#move(id, vec2(boundary.next_down(), 0.0)).unwrap();
            }
            let point = vec2(boundary + 1.0, 1.0);
            assert!(field.find_with_collision_point(point).copied().eq([id]));
            assert!(field.find_with_hint_point(point).copied().eq([id]));
        }
    }

    #[test]
    fn search_across_pages() {
        let mut field = EntityField::new(EntityFieldInfo {
            entities: vec![EntityInfo {
                display_name: String::new(),
                description: String::new(),
                collision_rect: Some(Rect2::new(Vec2::ZERO, Vec2::ONE)),
                hint_rect: Rect2::new(Vec2::ZERO, Vec2::splat(3.0)),
                y_sorting: false,
            }],
        });
        let id = field.insert(Entity { coord: Vec2::splat(-0.25), ..Default::default() }).unwrap();
        let corner = Vec2::splat(0.75);
        assert!(field.find_with_collision_point(corner).copied().eq([id]));
        assert!(field.find_with_hint_point(corner + Vec2::ONE).copied().eq([id]));
        field.r#move(id, Vec2::splat(128.0)).unwrap();
        assert!(field.find_with_collision_point(corner).next().is_none());
        assert!(field.find_with_collision_point(Vec2::splat(128.0)).copied().eq([id]));
        field.remove(id).unwrap();
        assert!(field.find_with_collision_point(Vec2::splat(128.0)).next().is_none());
    }

    #[test]
    fn collision_entity() {
        let mut field = make_entity_field();

        let id0 = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();
        let id1 = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 4.0),
                ..Default::default()
            })
            .unwrap();
        let _ = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 5.0),
                ..Default::default()
            })
            .unwrap();

        let point = Vec2::new(-1.0, 4.0);
        let vec = field.find_with_collision_point(point).map(|id| *id).collect::<Vec<_>>();
        assert!(vec.contains(&id0));
        assert!(vec.contains(&id1));

        let rect = Rect2::new(Vec2::new(-1.0, 3.0), Vec2::new(-1.0, 4.0));
        let vec = field.find_with_collision_rect(rect).map(|id| *id).collect::<Vec<_>>();
        assert!(vec.contains(&id0));
        assert!(vec.contains(&id1));
    }

    #[test]
    fn hint_entity() {
        let mut field = make_entity_field();

        let id0 = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();
        let id1 = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 4.0),
                ..Default::default()
            })
            .unwrap();
        let _ = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 5.0),
                ..Default::default()
            })
            .unwrap();

        let point = Vec2::new(-1.0, 4.0);
        let vec = field.find_with_hint_point(point).map(|id| *id).collect::<Vec<_>>();
        assert!(vec.contains(&id0));
        assert!(vec.contains(&id1));

        let rect = Rect2::new(Vec2::new(-1.0, 3.0), Vec2::new(-1.0, 4.0));
        let vec = field.find_with_hint_rect(rect).map(|id| *id).collect::<Vec<_>>();
        assert!(vec.contains(&id0));
        assert!(vec.contains(&id1));
    }

    #[test]
    fn entity_page() {
        let mut field = make_entity_field();

        let _ = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 3.0),
                ..Default::default()
            })
            .unwrap();
        let _ = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 4.0),
                ..Default::default()
            })
            .unwrap();
        let _ = field
            .insert(Entity {
                archetype_id: 1,
                coord: Vec2::new(-1.0, 5.0),
                ..Default::default()
            })
            .unwrap();

        assert!(field.get_page(IVec2::new(0, 0)).is_err());

        let page = field.get_page(IVec2::new(-1, 0)).unwrap();
        assert_eq!(page.entities.len(), 3);
    }
}
