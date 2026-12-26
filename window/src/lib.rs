//! Mochi Files' window. `logic` keeps what it shows and decides what keys and clicks mean, `view` draws that, both
//! without Windows; `shell` holds the window, the painter and the threads' news together.

mod aloud;
mod chrome;
mod frames;
pub mod logic;
pub mod settings;
pub mod setup;
mod shell;
pub mod sizes;
mod stand;
pub mod view;

pub use shell::{Options, run};
