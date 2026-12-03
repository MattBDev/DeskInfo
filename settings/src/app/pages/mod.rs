//! # The pages of the settings window
//!
//! Each file adds one or two `view`-style methods to `Settings` (an `impl` block can be split
//! across files in Rust). Each method only reads the state and returns the controls to show.

mod appearance;
mod background;
mod behavior;
mod content;
mod layout;
mod line_editor;
mod preview;
