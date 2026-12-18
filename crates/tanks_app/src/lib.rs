//! Application-layer support for the tanks game.
//!
//! This crate contains the presentation-facing pieces that are independent of
//! the simulation and networking crates. The modules here cover persistent
//! player settings, high scores, and the atomic RON files that store them.
//!
//! The binary target composes these modules with Bevy's app lifecycle;
//! everything in this library is usable without starting a window or an event
//! loop.

pub mod app;
pub mod assets;
pub mod audio;
pub mod highscores;
pub mod hud;
pub mod input;
pub mod persistence;
pub mod render;
pub mod resources;
pub mod settings;
pub mod states;
pub mod ui;
