pub mod animal;
pub mod automation;
pub mod breakable;
pub mod content;
pub mod crafting;
pub mod equipment;
pub mod generator;
pub mod industry;
pub mod inventory;
pub mod item_entity;
pub mod logistics;
pub mod movement;
pub mod particle;
pub mod player;
pub mod selection;

#[derive(Debug, PartialEq)]
pub enum CommandError {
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
