//! The Windows system calls only Mochi Files makes, wrapped in safe functions. What Mochi Shell makes too is in
//! mochi-windows.

pub mod bin;
pub mod change;
mod com;
pub mod dates;
pub mod icon;
pub mod job;
pub mod known;
pub mod open;
pub mod place;
pub mod reader;
pub mod strip;
pub mod watch;

pub use windows::core::{Error, Result};
