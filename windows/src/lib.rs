//! The Windows system calls only Mochi Files makes, wrapped in safe functions. What Mochi Shell makes too is in
//! mochi-windows.

pub mod access;
pub mod admin;
pub mod bin;
pub mod change;
pub mod clip;
mod com;
pub mod copy;
pub mod dates;
pub mod digest;
pub mod drag;
pub mod holders;
pub mod icon;
mod items;
pub mod job;
pub mod journal;
pub mod known;
pub mod list;
pub mod memory;
pub mod menu;
pub mod open;
pub mod place;
pub mod play;
pub mod preview;
pub mod reader;
pub mod registry;
pub mod spin;
pub mod stand_in;
pub mod strip;
pub mod watch;
pub mod win_e;

pub use windows::core::{Error, Result};
