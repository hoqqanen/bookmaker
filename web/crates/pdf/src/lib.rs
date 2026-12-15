//! Everything Bookmaker does to existing PDFs: clean-up, signature
//! imposition, and preview rendering.

pub mod adjust;
pub mod impose;
pub mod plan;
pub mod render;
#[cfg(target_arch = "wasm32")]
mod wasm;
