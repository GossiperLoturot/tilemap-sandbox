# tilemap-sandbox

[Japanese](README_ja.md)

https://github.com/user-attachments/assets/ae6506b4-adf1-48a7-a533-bed07a2e1794

![image](https://github.com/user-attachments/assets/2bbd5937-ccb6-4263-9c7d-7d4177f581b5)

## Overview

**tilemap-sandbox** is a tile-based 2D game development framework built using Rust and the Godot game engine. This project aims to construct a 2D tile-based world featuring dynamically editable tiles, blocks, and entities.

## Features

The primary features are as follows:

* **Separation of Concerns** : A well-structured design leveraging the high flexibility of the Godot game engine and the execution efficiency and type safety provided by Rust.
* **Efficient Data Management** : Efficient handling of tiles, blocks, and entities through the use of spatial indexing.
* **Flexible Extensibility** : Highly customizable event loop management for tasks such as procedural world generation, player movement, and animal AI behavior control.

## Extensibility

The following elements can be extended:

* New tiles, blocks, entities, and items
* New event loops
* New API endpoints for both Godot and Rust

## Project Structure and Extensibility

This project is composed of a single Godot project and two Rust crates:

* `/` : The Godot project, responsible for rendering and handling input events, and serves as the entry point of the application.
* `/native-core` : Contains core systems such as data flow and views.
* `/native-main` : Implements user-defined features and exposes APIs to the Godot engine.

## World content

Edit [content/world.toml](content/world.toml) and reopen the world to apply changes. The bundled file defines the standard world and serves as a set of working examples. The loader reports the file and offending entry if a definition or its assets cannot be loaded.

| Entry | What to edit |
| --- | --- |
| `[[tiles]]`, `[[blocks]]`, `[[entities]]` | Set the unique `id`, display name, and sprite variants. Bounds use `[[min_x, min_y], [max_x, max_y]]` in world units. Block `size` is the placement footprint in cells. |
| `[[items]]` | Set the unique `id`, display name, icon resource path, and description. |
| `[[generators]]` | Use `per_cell` with `probability` for a tile or block, or `random_entity` with `density` for passive or wandering entities. Both values range from 0 to 1. Rules run in file order within each chunk. |
| `[[recipes]]` | Specify `ticks` at 24 ticks per second and item stacks as `{ item = "id", amount = 1 }`. Omit `take` for generation without ingredients. |
| `harvest` / `automation` | A harvest can drop an item, and a tile harvest specifies a replacement tile. An automation block names its equipment item in `automation.item` and can declare a recipe, ports, transfer rate, and inventory limits. Port offsets count from zero along the edge. |
| `behavior` | Configure player movement, spawn and inventory, animal wandering, dropped-item pickup, or break particles. Each world has exactly one `player`, one `item_drop`, and one `break_particle` definition. |

To add an animal, copy a `wander` entity, give it a new ID, and add a `random_entity` rule pointing to that ID. Wandering entities use idle and walk sprite variants in that order. The player uses idle, reversed idle, walk, and reversed walk. Import sprite frames as uncompressed Godot `Image` resources, up to 1022 × 1022 pixels per frame.

To add equipment, define its inventory item and reference its ID in the automation block's `item` field. Use `collision_rect` for solid equipment and `starting_items` to supply equipment when opening a new world. Placement consumes one item. Dismantling drops the equipment and all inventory contents, including materials reserved by an active recipe. The toolbar shows available quantities in definition order, with number-key shortcuts for the first four entries.

When exporting from Godot, select **Export all resources in the project** so dynamically referenced images are included, and add `content/*.toml` to the non-resource export filter.
