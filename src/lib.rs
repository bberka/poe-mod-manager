//! Path of Exile Mod Manager engine library.
//!
//! Exposes the bundle/index codec, the patch definitions and the apply /
//! inspect / revert operations so both the CLI/Win32 binary and the GPUI
//! front-end share one implementation.

pub mod bundle;
pub mod cli;
pub mod game;
pub mod hash;
pub mod index;
pub mod net;
pub mod ooz;
pub mod ops;
pub mod patches;
pub mod ao_text;
pub mod patches_extra;
pub mod performance;
pub mod updates;
