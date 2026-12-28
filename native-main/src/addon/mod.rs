mod animal;
mod automation;
mod breakable;
pub(crate) mod content;
pub(crate) mod crafting;
pub(crate) mod equipment;
mod generator;
mod industry;
pub(crate) mod inventory;
mod item_entity;
pub(crate) mod logistics;
mod movement;
mod particle;
mod player;
mod selection;

pub use animal::*;
pub use automation::*;
pub use breakable::*;
pub use generator::*;
pub use item_entity::*;
pub use particle::*;
pub use player::*;
pub use selection::*;

#[derive(Debug, PartialEq)]
pub(crate) enum CommandError {
    MissingItems(&'static str),
    NotFound(&'static str),
    Rejected(&'static str),
}

impl From<&'static str> for CommandError {
    fn from(message: &'static str) -> Self {
        Self::Rejected(message)
    }
}

#[cfg(test)]
mod industry_tests;
