//! seamsmith: a texture editor that makes photos tile, for shader-sampled game textures.
//!
//! Run with an optional image or `.nova` project path to open it.

#![forbid(unsafe_code)]

mod app;
mod document;
mod export;
mod panels;
mod settings;
mod stochastic_view;
mod theme;
mod worker;

use game_toolkit::prelude::{AppConfig, Result, run};

/// Open the editor window.
fn main() -> Result<()> {
    run::<app::App>(AppConfig {
        title: "seamsmith".into(),
        width: 1600,
        height: 960,
        ..AppConfig::default()
    })
}
