use glam::*;
use godot::prelude::*;
use native_core as core;

use crate::addon::{
    animal, breakable, crafting, equipment, generator, inventory, item_entity, logistics, particle,
    player,
};

const PATH: &str = "res://content/world.toml";

#[cfg(test)]
const STANDARD: &str = include_str!("../../../content/world.toml");

type Result<T> = std::result::Result<T, String>;

type Bounds = [[f32; 2]; 2];

#[derive(serde::Deserialize)]
struct Content {
    craft_limit: u32,
    ticks_per_cell: u32,
    #[serde(default)]
    starting_items: Vec<StackDef>,
    tiles: Vec<TileDef>,
    blocks: Vec<BlockDef>,
    entities: Vec<EntityDef>,
    items: Vec<ItemDef>,
    #[serde(default)]
    recipes: Vec<RecipeDef>,
    #[serde(default)]
    generators: Vec<GeneratorDef>,
}

#[derive(serde::Deserialize)]
struct TileDef {
    #[serde(default)]
    actions: Vec<super::interaction::InteractionDef>,
    id: String,
    display_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    collision: bool,
    sprites: Vec<SpriteDef>,
    harvest: Option<TileHarvestDef>,
}

#[derive(serde::Deserialize)]
struct BlockDef {
    #[serde(default)]
    actions: Vec<super::interaction::InteractionDef>,
    id: String,
    display_name: String,
    #[serde(default)]
    description: String,
    size: [i32; 2],
    rendering_rect: Bounds,
    collision_rect: Option<Bounds>,
    #[serde(default)]
    y_sorting: bool,
    sprites: Vec<SpriteDef>,
    harvest: Option<BlockHarvestDef>,
    automation: Option<AutomationDef>,
}

#[derive(serde::Deserialize)]
struct CargoDef {
    max_variety: u32,
    max_stack: u32,
}
#[derive(serde::Deserialize)]
struct EntityDef {
    cargo: Option<CargoDef>,
    #[serde(default)]
    actions: Vec<super::interaction::InteractionDef>,
    id: String,
    display_name: String,
    #[serde(default)]
    description: String,
    rendering_rect: Bounds,
    collision_rect: Option<Bounds>,
    #[serde(default)]
    y_sorting: bool,
    sprites: Vec<SpriteDef>,
    behavior: Option<Behavior>,
}

#[derive(serde::Deserialize)]
#[serde(remote = "core::dataflow::ItemKind", rename_all = "snake_case")]
enum ItemKindDef {
    Solid,
    Liquid,
    Energy,
}

#[derive(serde::Deserialize)]
struct ItemDef {
    #[serde(default)]
    actions: Vec<super::interaction::InteractionDef>,
    #[serde(default, deserialize_with = "ItemKindDef::deserialize")]
    kind: core::dataflow::ItemKind,
    id: String,
    display_name: String,
    icon: String,
    #[serde(default)]
    description: String,
}

#[derive(serde::Deserialize)]
struct SpriteDef {
    images: Vec<String>,
    #[serde(default)]
    step_tick: u16,
    #[serde(default, rename = "loop")]
    is_loop: bool,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Behavior {
    Player(player::PlayerSettings),
    Wander(animal::WanderSettings),
    ItemDrop(item_entity::DropSettings),
    BreakParticle(particle::ParticleSettings),
}

#[derive(serde::Deserialize)]
struct StackDef {
    item: String,
    amount: u32,
}

#[derive(serde::Deserialize)]
struct TileHarvestDef {
    replacement: String,
    drop: Option<StackDef>,
}

#[derive(serde::Deserialize)]
struct BlockHarvestDef {
    drop: Option<StackDef>,
}

#[derive(serde::Deserialize)]
struct AutomationDef {
    #[serde(default)]
    role: String,
    #[serde(default)]
    belt: bool,
    item: String,
    #[serde(default)]
    input: bool,
    #[serde(default)]
    output: bool,
    recipe: Option<String>,
    max_variety: u32,
    max_stack: u32,
    rate: u32,
}

#[derive(serde::Deserialize)]
struct RecipeDef {
    #[serde(default)]
    craft_score: u32,
    required_machine: Option<String>,
    id: String,
    ticks: u32,
    #[serde(default)]
    take: Vec<StackDef>,
    give: Vec<StackDef>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum GeneratorDef {
    PerCell { target: String, probability: f32 },
    RandomEntity { target: String, density: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Tile,
    Block,
    Entity,
    Item,
    Recipe,
}

type Ids<'a> = ahash::AHashMap<&'a str, (Kind, u16)>;

struct Resolved {
    inventories: Vec<(String, core::InventoryInfo)>,
    generators: Vec<Box<dyn generator::Generator>>,
    equipment: equipment::EquipmentResource,
    logistics: logistics::LogisticsResource,
    crafting: crafting::CraftingResource,
    inventory: inventory::InventoryResource,
    harvest: breakable::BreakableResource,
    player: (u16, player::PlayerSettings),
    starting_items: Vec<core::dataflow::ItemStack>,
    drop: (u16, item_entity::DropSettings),
    particle: (u16, particle::ParticleSettings),
}

pub fn load_builder() -> Result<core::ContextBuilder> {
    let load = || {
        let mut file =
            godot::classes::FileAccess::open(PATH, godot::classes::file_access::ModeFlags::READ)
                .ok_or_else(|| {
                    format!(
                        "open failed ({:?})",
                        godot::classes::FileAccess::get_open_error()
                    )
                })?;
        let length = i64::try_from(file.get_length()).map_err(|err| err.to_string())?;
        let bytes = file.get_buffer(length);
        require(
            bytes.len() as u64 == length as u64,
            "could not read the complete file",
        )?;
        let source = std::str::from_utf8(bytes.as_slice()).map_err(|err| err.to_string())?;
        Content::parse(source)?.into_builder()
    };
    load().map_err(|err| format!("{PATH}: {err}"))
}

impl Content {
    fn parse(source: &str) -> Result<Self> {
        toml::from_str(source).map_err(|err| err.to_string())
    }

    fn ids(&self) -> Result<Ids<'_>> {
        let mut ids = Ids::new();
        add_ids(
            &mut ids,
            Kind::Tile,
            self.tiles.iter().map(|v| v.id.as_str()),
        )?;
        add_ids(
            &mut ids,
            Kind::Block,
            self.blocks.iter().map(|v| v.id.as_str()),
        )?;
        add_ids(
            &mut ids,
            Kind::Entity,
            self.entities.iter().map(|v| v.id.as_str()),
        )?;
        add_ids(
            &mut ids,
            Kind::Item,
            self.items.iter().map(|v| v.id.as_str()),
        )?;
        add_ids(
            &mut ids,
            Kind::Recipe,
            self.recipes.iter().map(|v| v.id.as_str()),
        )?;
        Ok(ids)
    }

    fn resolve(&self) -> Result<Resolved> {
        let ids = self.ids()?;
        let mut harvest_tiles = ahash::AHashMap::new();
        let mut harvest_blocks = ahash::AHashMap::new();

        for tile in &self.tiles {
            let (_, id) = ids[tile.id.as_str()];
            validate_sprites(&tile.id, &tile.sprites, 1)?;
            if let Some(info) = &tile.harvest {
                let replacement = lookup(&ids, &info.replacement, Kind::Tile, &tile.id)?;
                let drop = info
                    .drop
                    .as_ref()
                    .map(|stack| stack.resolve(&ids, &tile.id))
                    .transpose()?;
                harvest_tiles.insert(id, breakable::TileHarvest { replacement, drop });
            }
        }

        let recipes = self
            .recipes
            .iter()
            .map(|recipe| recipe.resolve(&ids))
            .collect::<Result<Vec<_>>>()?;
        let mut catalog = Vec::new();
        let mut definitions = ahash::AHashMap::new();
        for block in &self.blocks {
            let (_, id) = ids[block.id.as_str()];
            require(
                block.size.iter().all(|&n| n > 0),
                format_args!("{}: size must be positive", block.id),
            )?;
            validate_geometry(&block.id, block.rendering_rect, block.collision_rect)?;
            validate_sprites(&block.id, &block.sprites, 1)?;
            if let Some(info) = &block.harvest {
                require(
                    block.automation.is_none(),
                    format_args!(
                        "{}: a block cannot define both harvest and automation",
                        block.id
                    ),
                )?;
                harvest_blocks.insert(
                    id,
                    info.drop
                        .as_ref()
                        .map(|stack| stack.resolve(&ids, &block.id))
                        .transpose()?,
                );
            }
            if let Some(settings) = &block.automation {
                // Global inventory occupies the first entry.
                let inventory_archetype_id = u16::try_from(catalog.len() + 1)
                    .map_err(|_| "too many inventory archetypes")?;
                let info = settings.resolve(
                    &ids,
                    &recipes,
                    &block.id,
                    block.size,
                    inventory_archetype_id,
                )?;
                catalog.push((id, block.display_name.clone()));
                definitions.insert(id, info);
            }
        }

        let mut player = None;
        let mut drop = None;
        let mut particle = None;
        for entity in &self.entities {
            let (_, id) = ids[entity.id.as_str()];
            validate_geometry(&entity.id, entity.rendering_rect, entity.collision_rect)?;
            let min_sprites = match entity.behavior {
                Some(Behavior::Player(settings)) => {
                    require(
                        settings.spawn.iter().all(|v| v.is_finite()) && positive(settings.speed),
                        format_args!("{}: invalid player spawn or speed", entity.id),
                    )?;
                    unique_role(&mut player, (id, settings), &entity.id, "player")?;
                    4
                }
                Some(Behavior::Wander(settings)) => {
                    require(
                        positive(settings.speed)
                            && valid_range(settings.rest_seconds)
                            && valid_range(settings.distance),
                        format_args!("{}: invalid wander speed or range", entity.id),
                    )?;
                    2
                }
                Some(Behavior::ItemDrop(settings)) => {
                    require(
                        positive(settings.attraction_radius)
                            && positive(settings.attraction_speed)
                            && positive(settings.pickup_radius)
                            && settings.pickup_radius <= settings.attraction_radius,
                        format_args!("{}: invalid attraction or pickup settings", entity.id),
                    )?;
                    unique_role(&mut drop, (id, settings), &entity.id, "item_drop")?;
                    1
                }
                Some(Behavior::BreakParticle(settings)) => {
                    require(
                        positive(settings.lifetime_seconds) && positive(settings.scatter_density),
                        format_args!("{}: invalid particle lifetime or density", entity.id),
                    )?;
                    unique_role(&mut particle, (id, settings), &entity.id, "break_particle")?;
                    1
                }
                None => 1,
            };
            validate_sprites(&entity.id, &entity.sprites, min_sprites)?;
        }

        let mut item_order: Vec<_> = (0..self.items.len()).collect();
        item_order.sort_unstable_by_key(|&index| &self.items[index].id);
        let mut item_priorities = vec![0; self.items.len()];
        for (priority, index) in item_order.into_iter().enumerate() {
            item_priorities[index] = priority;
        }
        let mut entries = Vec::new();
        for item in &self.items {
            let (_, id) = ids[item.id.as_str()];
            validate_path(&item.id, &item.icon)?;
            entries.push(inventory::CatalogEntry {
                id,
                icon: item.icon.clone(),
            });
        }

        let generators = self
            .generators
            .iter()
            .enumerate()
            .map(|(i, generator)| generator.resolve(&ids, self, i))
            .collect::<Result<_>>()?;
        let player = player.ok_or("missing entity with player behavior")?;
        let starting_items = self
            .starting_items
            .iter()
            .map(|stack| stack.resolve(&ids, "starting_items"))
            .collect::<Result<Vec<_>>>()?;
        let mut starting_kinds = ahash::AHashSet::new();
        require(
            u32::try_from(starting_items.len()).is_ok_and(|count| count <= 65536)
                && starting_items
                    .iter()
                    .all(|item| item.amount <= 64 && starting_kinds.insert(item.archetype_id)),
            "starting_items: duplicate item or starting items exceed global inventory limits",
        )?;
        for recipe in &recipes {
            require(
                recipe.machine.is_none_or(|m| definitions.contains_key(&m)),
                "required_machine: expected equipment",
            )?;
            require(
                recipe.take.is_empty() || recipe.score > 0,
                "craft_score must be positive",
            )?;
        }
        require(
            self.ticks_per_cell > 0 && self.craft_limit > 0,
            "invalid industry settings",
        )?;
        let equipment = equipment::EquipmentResource::new(catalog, definitions);
        let logistics = logistics::LogisticsResource::new(self.ticks_per_cell, item_priorities);
        let crafting = crafting::CraftingResource::new(self.craft_limit, recipes);
        let mut inventories = vec![(
            "inventory_global".to_owned(),
            core::InventoryInfo {
                kind: core::dataflow::ItemKind::Solid,
                max_variety: 65536,
                max_stack: 64,
            },
        )];
        for (id, _) in equipment.catalog() {
            let info = &equipment.definitions()[id];
            let name = format!("inventory_block:{}", self.blocks[*id as usize].id);
            inventories.push((
                name,
                core::InventoryInfo {
                    kind: core::dataflow::ItemKind::Solid,
                    max_variety: info.max_variety,
                    max_stack: info.max_stack,
                },
            ));
        }
        for entity in &self.entities {
            if let Some(c) = &entity.cargo {
                require(
                    entity.behavior.is_none()
                        && c.max_stack > 0
                        && c.max_variety > 0
                        && entity
                            .actions
                            .iter()
                            .any(|a| a.behavior == super::interaction::Behavior::Mount),
                    "Invalid cargo",
                )?;
                inventories.push((
                    format!("inventory_entity:{}", entity.id),
                    core::InventoryInfo {
                        kind: core::dataflow::ItemKind::Solid,
                        max_stack: c.max_stack,
                        max_variety: c.max_variety,
                    },
                ));
            }
        }
        for (name, _) in &inventories {
            require(
                !ids.contains_key(name.as_str()),
                format_args!("duplicate ID {name}"),
            )?;
        }
        Ok(Resolved {
            inventories,
            generators,
            equipment,
            logistics,
            crafting,
            inventory: inventory::InventoryResource::new(entries),
            harvest: breakable::BreakableResource::new(harvest_tiles, harvest_blocks),
            player,
            starting_items,
            drop: drop.ok_or("missing entity with item_drop behavior")?,
            particle: particle.ok_or("missing entity with break_particle behavior")?,
        })
    }

    fn into_builder(self) -> Result<core::ContextBuilder> {
        let resolved = self.resolve()?;
        let ids = self.ids()?;
        let mut defs = super::interaction::InteractionDefinitions::default();
        for (id, v) in self.items.iter().enumerate() {
            defs.add(0, id as u16, &v.actions)?;
        }
        for (&kind, info) in resolved.equipment.definitions() {
            if !info.belt {
                defs.register_place(info.item_id, kind)?;
            }
        }
        for (id, v) in self.tiles.iter().enumerate() {
            defs.add(1, id as u16, &v.actions)?;
        }
        for (id, v) in self.blocks.iter().enumerate() {
            let mut list = v.actions.clone();
            for a in &mut list {
                if let Some(item) = &a.item {
                    a.output = Some(lookup(&ids, item, Kind::Item, &v.id)?);
                }
            }
            defs.add(2, id as u16, &list)?;
        }
        for (id, v) in self.entities.iter().enumerate() {
            defs.add(3, id as u16, &v.actions)?;
        }
        defs.projectile = self
            .entities
            .iter()
            .position(|v| v.id == "entity_arrow")
            .map(|i| i as u16);
        let mut builder = core::ContextBuilder::new();
        builder.add_resource(|_| super::movement::MovementResource::default());
        builder.add_resource(|_| super::interaction::InteractionResource::default());
        for tile in self.tiles {
            let sprites = load_sprites(&tile.id, tile.sprites)?;
            builder.add_tile(tile.id, move |_| core::TileInfo {
                display_name: tile.display_name,
                description: tile.description,
                collision: tile.collision,
                sprites,
                event_handler: core::EventHandler::default(),
            });
        }
        for block in self.blocks {
            let sprites = load_sprites(&block.id, block.sprites)?;
            let event_handler = if block.automation.is_some() {
                core::EventHandler::new(equipment::EquipmentEventHandler)
            } else {
                core::EventHandler::new(super::interaction::BlockEventHandler)
            };
            builder.add_block(block.id, move |_| core::BlockInfo {
                display_name: block.display_name,
                description: block.description,
                sprites,
                size: IVec2::from_array(block.size),
                rendering_rect: rect(block.rendering_rect),
                collision_rect: block.collision_rect.map(rect),
                y_sorting: block.y_sorting,
                event_handler,
            });
        }
        for entity in self.entities {
            let sprites = load_sprites(&entity.id, entity.sprites)?;
            let event_handler = match entity.behavior {
                Some(Behavior::Player(_)) => core::EventHandler::new(player::PlayerEventHandler),
                Some(Behavior::Wander(settings)) => {
                    core::EventHandler::new(animal::AnimalEventHandler(settings))
                }
                Some(Behavior::ItemDrop(_)) => {
                    core::EventHandler::new(item_entity::ItemEntityEventHandler)
                }
                Some(Behavior::BreakParticle(_)) => {
                    core::EventHandler::new(particle::ParticleEventHandler)
                }
                None if entity.cargo.is_some() => {
                    let index = resolved
                        .inventories
                        .iter()
                        .position(|(name, _)| name == &format!("inventory_entity:{}", entity.id))
                        .unwrap();
                    core::EventHandler::new(inventory::CargoHandler(
                        u16::try_from(index).map_err(|_| "Too many inventories")?,
                    ))
                }
                None => core::EventHandler::new(super::interaction::EntityEventHandler),
            };
            builder.add_entity(entity.id, move |_| core::EntityInfo {
                display_name: entity.display_name,
                description: entity.description,
                sprites,
                rendering_rect: rect(entity.rendering_rect),
                collision_rect: entity.collision_rect.map(rect),
                y_sorting: entity.y_sorting,
                event_handler,
            });
        }
        for item in self.items {
            let icon = try_load::<godot::classes::Resource>(&item.icon)
                .map_err(|err| format!("{}: cannot load icon {}: {err}", item.id, item.icon))?;
            require(
                icon.clone().try_cast::<godot::classes::Image>().is_ok()
                    || icon.try_cast::<godot::classes::Texture2D>().is_ok(),
                format_args!(
                    "{}: icon {} must be an Image or Texture2D",
                    item.id, item.icon
                ),
            )?;
            builder.add_item(item.id, move |_| core::ItemInfo {
                kind: item.kind,
                display_name: item.display_name,
                description: item.description,
            });
        }

        let Resolved {
            inventories,
            generators,
            equipment,
            logistics,
            crafting,
            inventory,
            harvest,
            player,
            starting_items,
            drop,
            particle,
        } = resolved;
        for (name, inventory) in inventories {
            builder.add_inventory(name, move |_| inventory);
        }
        builder.add_resource(move |_| generator::GeneratorResource::new(generators));
        builder.add_resource(move |_| defs);
        builder.add_resource(move |_| equipment);
        builder.add_resource(move |_| logistics);
        builder.add_resource(move |_| crafting);
        builder.add_resource(move |_| inventory);
        builder.add_resource(move |_| inventory::StartingItems(starting_items));
        builder.add_resource(move |_| harvest);
        builder.add_resource(move |_| player::PlayerResource::new(player.1));
        builder.add_resource(move |_| {
            player::PlayerSpawnResource::new(player.0, Vec2::from_array(player.1.spawn))
        });
        builder.add_resource(|_| animal::AnimalResource::new());
        builder.add_resource(move |_| item_entity::ItemEntityResource::new(drop.0, drop.1));
        builder.add_resource(move |_| particle::ParticleResource::new(particle.0, particle.1));
        Ok(builder)
    }
}

impl RecipeDef {
    fn resolve(&self, ids: &Ids<'_>) -> Result<crafting::Recipe> {
        require(
            self.ticks > 0 && !self.give.is_empty(),
            format_args!(
                "{}: a recipe needs positive ticks and at least one output",
                self.id
            ),
        )?;
        let resolve = |stacks: &[StackDef]| {
            stacks
                .iter()
                .map(|stack| stack.resolve(ids, &self.id))
                .collect::<Result<Vec<_>>>()
        };
        let take = resolve(&self.take)?;
        let give = resolve(&self.give)?;
        let mut kinds = ahash::AHashSet::new();
        require(
            take.iter()
                .chain(&give)
                .all(|item| kinds.insert(item.archetype_id)),
            format_args!(
                "{}: each item must occur only once across the recipe inputs and outputs",
                self.id
            ),
        )?;
        Ok(crafting::Recipe {
            score: self.craft_score,
            machine: self
                .required_machine
                .as_deref()
                .map(|m| lookup(ids, m, Kind::Block, &self.id))
                .transpose()?,
            ticks: self.ticks,
            take,
            give,
        })
    }
}

impl AutomationDef {
    fn resolve(
        &self,
        ids: &Ids<'_>,
        recipes: &[crafting::Recipe],
        owner: &str,
        size: [i32; 2],
        inventory_archetype_id: u16,
    ) -> Result<equipment::EquipmentInfo> {
        require(
            matches!(self.role.as_str(), "" | "inlet" | "assembler"),
            format_args!("{owner}: unknown role"),
        )?;
        let process = self
            .recipe
            .as_deref()
            .map(|key| {
                lookup(ids, key, Kind::Recipe, owner)
                    .map(|id| recipes[usize::from(id)].to_process())
            })
            .transpose()?;
        require(
            !self.input
                || !process
                    .as_ref()
                    .is_some_and(|recipe| recipe.take.is_empty()),
            format_args!("{owner}: an input port requires an input inventory"),
        )?;
        let info = equipment::EquipmentInfo {
            inventory_archetype_id,
            role: self.role.clone(),
            belt: self.belt,
            item_id: lookup(ids, &self.item, Kind::Item, owner)?,
            input: self.input,
            output: self.output,
            process,
            max_variety: self.max_variety,
            max_stack: self.max_stack,
            rate: self.rate,
        };
        require(
            info.is_valid(IVec2::from_array(size)),
            format_args!("{owner}: invalid ports, rate or inventory limits for this recipe"),
        )?;
        Ok(info)
    }
}

impl StackDef {
    fn resolve(&self, ids: &Ids<'_>, owner: &str) -> Result<core::dataflow::ItemStack> {
        require(
            self.amount > 0,
            format_args!("{owner}: amount for {} must be positive", self.item),
        )?;
        let archetype_id = lookup(ids, &self.item, Kind::Item, owner)?;
        Ok(core::dataflow::ItemStack {
            archetype_id,
            amount: self.amount,
        })
    }
}

impl GeneratorDef {
    fn resolve(
        &self,
        ids: &Ids<'_>,
        content: &Content,
        index: usize,
    ) -> Result<Box<dyn generator::Generator>> {
        let owner = format!("generators[{}]", index + 1);
        match self {
            Self::PerCell {
                target,
                probability,
            } => {
                require(
                    (0.0..=1.0).contains(probability),
                    format_args!("{owner}: probability must be between 0 and 1"),
                )?;
                let Some(&(kind @ (Kind::Tile | Kind::Block), archetype_id)) =
                    ids.get(target.as_str())
                else {
                    return Err(format!(
                        "{owner}: expected a tile or block ID, got {target}"
                    ));
                };
                Ok(Box::new(generator::DiscreteGenerator {
                    probability: *probability,
                    sample_fn: move |flow: &mut core::dataflow::Dataflow, coord| {
                        if kind == Kind::Tile {
                            let _ = flow.insert_tile(core::dataflow::Tile {
                                archetype_id,
                                coord,
                                ..Default::default()
                            });
                        } else {
                            let _ = flow.insert_block(core::dataflow::Block {
                                archetype_id,
                                coord,
                                ..Default::default()
                            });
                        }
                    },
                }))
            }
            Self::RandomEntity { target, density } => {
                require(
                    (0.0..=1.0).contains(density),
                    format_args!("{owner}: density must be between 0 and 1"),
                )?;
                let archetype_id = lookup(ids, target, Kind::Entity, &owner)?;
                require(
                    matches!(
                        content.entities[usize::from(archetype_id)].behavior,
                        None | Some(Behavior::Wander(_))
                    ),
                    format_args!("{owner}: {target} requires a special spawn system"),
                )?;
                Ok(Box::new(generator::RandomGenerator {
                    probability: *density,
                    sample_fn: move |flow: &mut core::dataflow::Dataflow, coord| {
                        let _ = flow.insert_entity(core::dataflow::Entity {
                            archetype_id,
                            coord,
                            ..Default::default()
                        });
                    },
                }))
            }
        }
    }
}

fn require(valid: bool, reason: impl ToString) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(reason.to_string())
    }
}

fn add_ids<'a>(ids: &mut Ids<'a>, kind: Kind, keys: impl Iterator<Item = &'a str>) -> Result<()> {
    for (index, key) in keys.enumerate() {
        require(!key.trim().is_empty(), format_args!("empty {kind:?} ID"))?;
        let id = u16::try_from(index).map_err(|_| format!("too many {kind:?} definitions"))?;
        require(id < u16::MAX, format_args!("too many {kind:?} definitions"))?;
        require(
            ids.insert(key, (kind, id)).is_none(),
            format_args!("duplicate ID {key}"),
        )?;
    }
    Ok(())
}

fn lookup(ids: &Ids<'_>, key: &str, kind: Kind, owner: &str) -> Result<u16> {
    match ids.get(key) {
        Some(&(actual, id)) if actual == kind => Ok(id),
        _ => Err(format!("{owner}: expected a {kind:?} ID, got {key}")),
    }
}

fn unique_role<T>(slot: &mut Option<T>, value: T, owner: &str, role: &str) -> Result<()> {
    require(
        slot.replace(value).is_none(),
        format_args!("{owner}: duplicate {role} behavior"),
    )
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn valid_range([min, max]: [f32; 2]) -> bool {
    min >= 0.0 && max.is_finite() && positive(max - min)
}

fn rect([min, max]: Bounds) -> core::Rect2 {
    core::Rect2::new(Vec2::from_array(min), Vec2::from_array(max))
}

fn validate_geometry(id: &str, rendering: Bounds, collision: Option<Bounds>) -> Result<()> {
    let check = |field: &str, bounds| {
        require(
            rect(bounds).size().to_array().into_iter().all(positive),
            format_args!("{id}: {field} needs finite coordinates with min < max"),
        )
    };
    check("rendering_rect", rendering)?;
    if let Some(bounds) = collision {
        check("collision_rect", bounds)?;
    }
    Ok(())
}

fn validate_path(id: &str, path: &str) -> Result<()> {
    require(
        path.strip_prefix("res://")
            .is_some_and(|path| !path.is_empty()),
        format_args!("{id}: image path must start with res:// ({path})"),
    )
}

fn validate_sprites(id: &str, sprites: &[SpriteDef], min: usize) -> Result<()> {
    require(
        sprites.len() >= min,
        format_args!("{id}: expected at least {min} sprite variants"),
    )?;
    for sprite in sprites {
        require(
            !sprite.images.is_empty() && (sprite.images.len() == 1 || sprite.step_tick > 0),
            format_args!(
                "{id}: each sprite needs frames and multi-frame sprites need a positive step_tick"
            ),
        )?;
        for path in &sprite.images {
            validate_path(id, path)?;
        }
    }
    Ok(())
}

fn load_sprites(id: &str, sprites: Vec<SpriteDef>) -> Result<Vec<core::SpriteInfo>> {
    sprites
        .into_iter()
        .map(|sprite| {
            let images = sprite
                .images
                .into_iter()
                .map(|path| {
                    let image = try_load::<godot::classes::Image>(&path)
                        .map_err(|err| format!("{id}: cannot load sprite {path}: {err}"))?;
                    require(
                        !image.is_empty() && !image.is_compressed(),
                        format_args!("{id}: sprite {path} must be an uncompressed, nonempty Image"),
                    )?;
                    Ok(image)
                })
                .collect::<Result<_>>()?;
            Ok(core::SpriteInfo {
                images,
                step_tick: sprite.step_tick,
                is_loop: sprite.is_loop,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use native_core as core;

    use crate::addon::content;

    #[test]
    fn item_kinds_default_to_solid() {
        let base = "id = 'test'\ndisplay_name = 'Test'\nicon = 'test.png'\n";
        assert_eq!(
            toml::from_str::<content::ItemDef>(base).unwrap().kind,
            core::dataflow::ItemKind::Solid
        );
        for (name, kind) in [
            ("liquid", core::dataflow::ItemKind::Liquid),
            ("energy", core::dataflow::ItemKind::Energy),
        ] {
            let def: content::ItemDef = toml::from_str(&format!("{base}kind = '{name}'")).unwrap();
            assert_eq!(def.kind, kind);
        }
    }

    #[test]
    fn bundled_content_resolves() {
        let content = content::Content::parse(content::STANDARD).unwrap();
        let resolved = content.resolve().unwrap();
        assert_eq!(resolved.generators.len(), 9);
        assert_eq!(resolved.equipment.catalog().len(), 6);
        assert_eq!(resolved.harvest.tiles().len(), 1);
        assert_eq!(resolved.harvest.blocks().len(), 5);
        assert_eq!(resolved.inventory.entries().len(), 16);
        assert_eq!(resolved.starting_items.len(), 9);
    }

    #[test]
    fn invalid_content_identifies_the_field_or_definition() {
        for (old, new, error) in [
            (
                "id = \"tile_grass\"",
                "id = \"tile_dirt\"",
                "duplicate ID tile_dirt",
            ),
            (
                "replacement = \"tile_dirt\"",
                "replacement = \"item_grass\"",
                "tile_grass",
            ),
            (
                "give = [{ item = \"demo:ingot\"",
                "give = [{ item = \"demo:ore\"",
                "smelt_iron",
            ),
            ("ticks = 24", "ticks = 0", "mine_ore"),
            ("kind = \"wander\"", "kind = \"invalid\"", "invalid"),
            (
                "rest_seconds = [1.0, 4.0]",
                "rest_seconds = [4.0, 1.0]",
                "entity_pig",
            ),
            (
                "belt = true",
                "belt = true, role = \"invalid\"",
                "demo:belt",
            ),
            (
                "item = \"demo:ingot\"",
                "item = \"tile_grass\"",
                "smelt_iron",
            ),
            (
                "automation = { item = \"demo:miner_item\"",
                "automation = { item = \"tile_grass\"",
                "demo:miner",
            ),
            (
                "item = \"demo:miner_item\", amount = 1",
                "item = \"demo:miner_item\", amount = 65",
                "starting_items",
            ),
            ("probability = 0.75", "probability = nan", "generators[1]"),
        ] {
            let source = content::STANDARD.replacen(old, new, 1);
            let err = content::Content::parse(&source)
                .and_then(|content| content.resolve())
                .err()
                .unwrap();
            assert!(err.contains(error), "{err}");
        }
    }
}
