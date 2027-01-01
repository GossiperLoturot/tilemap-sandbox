pub mod animal;
pub mod automation;
pub mod breakable;
pub mod combat;
pub mod content;
pub mod crafting;
pub mod equipment;
pub mod generator;
pub mod interaction;
pub mod inventory;
pub mod item_entity;
pub mod logistics;
pub mod movement;
pub mod particle;
pub mod player;
pub mod projectile;
pub mod selection;
pub mod vehicle;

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
