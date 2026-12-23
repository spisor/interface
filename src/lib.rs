//! spisor's interface: the `ui` word, which draws runtime's `ui` service and decides nothing C can answer.

pub mod browser;
pub mod clock;
pub mod command_line;
pub mod components;
pub mod model;
pub mod pages;
pub mod presentation;
pub mod runtime_client;
pub mod signals;
pub mod terminal;
pub mod theme;
pub mod window;
pub mod work;

#[cfg(test)]
#[path = "../theme/generate.rs"]
mod token_reader;
