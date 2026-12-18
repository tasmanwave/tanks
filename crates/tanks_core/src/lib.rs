//! Shared simulation, rules, arena content, and AI for the tanks game.

pub mod arena;
pub mod bots;
pub mod components;
pub mod config;
pub mod content;
pub mod input;
pub mod pathfinding;
pub mod sim;

pub use arena::*;
pub use bots::*;
pub use components::*;
pub use config::*;
pub use content::*;
pub use input::*;
pub use sim::*;
